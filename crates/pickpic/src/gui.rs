//! A native window showing an egui view, drawn by [`crate::raster`].

use crate::app::Shared;
use crate::clipboard;
use crate::raster::{Pictures, Raster, Target};
use anyhow::{anyhow, Context as _, Result};
use egui::epaint::text::{FontData, FontDefinitions};
use egui::epaint::ClippedPrimitive;
use egui::{Color32, CornerRadius, Event, FontFamily, RawInput, Stroke, ViewportId};
use pickpic_core::config::Theme;
use pickpic_core::i18n::{self, Locale};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use winit::event::WindowEvent;
use winit::window::Window;

pub const ACCENT: Color32 = Color32::from_rgb(46, 196, 182);
pub const ON_ACCENT: Color32 = Color32::from_rgb(6, 36, 34);
pub const DANGER: Color32 = Color32::from_rgb(235, 87, 87);

pub trait View {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx);
    /// Localized window title, when the window title changes with the language.
    fn title(&self) -> Option<String> {
        None
    }
    /// Lets the application reach view-specific methods.
    fn as_any(&mut self) -> &mut dyn std::any::Any;
}

/// What a view can reach besides its own state.
pub struct Cx<'a> {
    pub shared: &'a mut Shared,
    pub pictures: &'a mut Pictures,
    pub window: &'a Window,
    /// Set to close this window after the frame.
    pub close: bool,
}

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

/// Keeps egui from connecting each window to the clipboard of Wayland by itself. If such
/// a connection ends while the desktop announces something new in the clipboard, which
/// it does whenever another window comes to the front, libwayland loses count of the
/// objects and the whole program ends. Without it, egui uses the clipboard the same way
/// as the rest of this program.
struct NoDisplay;

impl HasDisplayHandle for NoDisplay {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

pub struct Gui {
    pub window: Rc<Window>,
    pub view: Box<dyn View>,
    pub repaint_at: Option<Instant>,
    surface: Surface,
    ctx: egui::Context,
    state: egui_winit::State,
    raster: Raster,
    pictures: Pictures,
}

impl Gui {
    pub fn new(window: Window, view: Box<dyn View>, theme: Theme) -> Result<Self> {
        let window = Rc::new(window);
        let error = |e: softbuffer::SoftBufferError| anyhow!("cannot draw into the window: {e}");
        let context = softbuffer::Context::new(window.clone()).map_err(error)?;
        let surface = Surface::new(&context, window.clone()).map_err(error)?;
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts(i18n::locale()));
        apply_theme(&ctx, theme);
        let state = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            &NoDisplay,
            Some(window.scale_factor() as f32),
            None,
            Some(8192),
        );
        window.set_ime_allowed(true);
        window.request_redraw();
        let (raster, pictures) = (Raster::default(), Pictures::default());
        Ok(Self { window, view, repaint_at: None, surface, ctx, state, raster, pictures })
    }

    pub fn set_theme(&self, theme: Theme) {
        apply_theme(&self.ctx, theme);
        self.window.request_redraw();
    }

    pub fn set_locale(&self, locale: Locale) {
        self.ctx.set_fonts(fonts(locale));
        self.window.request_redraw();
    }

    pub fn on_event(&mut self, event: &WindowEvent) {
        if self.state.on_window_event(&self.window, event).repaint {
            self.window.request_redraw();
        }
    }

    /// Runs the view and shows the result. Returns true if it wants to close.
    pub fn redraw(&mut self, shared: &mut Shared) -> Result<bool> {
        let size = self.window.inner_size();
        let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(false);
        };
        self.repaint_at = None;
        let info = self.state.egui_input_mut().viewports.entry(ViewportId::ROOT).or_default();
        egui_winit::update_viewport_info(info, &self.ctx, &self.window, false);
        let mut input = self.state.take_egui_input(&self.window);

        let (view, pictures, window) = (&mut self.view, &mut self.pictures, &self.window);
        let mut close = false;
        let mut output = egui::FullOutput::default();
        for events in one_button_each(std::mem::take(&mut input.events)) {
            let input = RawInput { events, ..input.take() };
            output.append(self.ctx.run_ui(input, |ui| {
                let mut cx = Cx { shared, pictures, window, close: false };
                view.ui(ui, &mut cx);
                close |= cx.close;
            }));
            if close {
                break;
            }
        }
        for command in &mut output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                *text = clipboard::for_system(std::mem::take(text));
            }
        }
        self.state.handle_platform_output(&self.window, output.platform_output);
        let delay = output.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        if delay.is_zero() {
            self.window.request_redraw();
        } else {
            self.repaint_at = Instant::now().checked_add(delay);
        }

        let mut textures = output.textures_delta;
        self.raster.update(&textures);
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let shown = self.show(width, height, output.pixels_per_point, &primitives);
        // Even after a failed frame, or textures would pile up.
        self.raster.free(&textures);
        textures.clear();
        shown.map(|()| close)
    }

    fn show(
        &mut self,
        width: NonZeroU32,
        height: NonZeroU32,
        scale: f32,
        primitives: &[ClippedPrimitive],
    ) -> Result<()> {
        let error = |e: softbuffer::SoftBufferError| anyhow!("cannot draw into the window: {e}");
        self.surface.resize(width, height).map_err(error)?;
        let mut buffer = self.surface.buffer_mut().map_err(error)?;
        let (width, height) = (width.get() as usize, height.get() as usize);
        let mut target = Target { pixels: &mut buffer, width, height };
        self.raster.paint(&mut target, scale, primitives, &self.pictures);
        self.window.pre_present_notify();
        buffer.present().map_err(error).context("cannot show the frame")
    }
}

/// Divides what happened since the last frame, so that no part has more than one mouse
/// button pressed or released. egui looks only at the state after all of it: when frames
/// take long, it would miss quick strokes, or take two of them for one.
fn one_button_each(events: Vec<Event>) -> Vec<Vec<Event>> {
    let is_button = |event: &Event| matches!(event, Event::PointerButton { .. });
    let mut parts = vec![Vec::new()];
    for event in events {
        let part = parts.last_mut().expect("there is always one");
        if !part.is_empty() && (is_button(&event) || part.iter().any(is_button)) {
            parts.push(vec![event]);
        } else {
            part.push(event);
        }
    }
    parts
}

/// Discovered system CJK fonts loaded once and shared by all windows.
fn system_fonts() -> &'static [(String, Arc<FontData>)] {
    static FONTS: OnceLock<Vec<(String, Arc<FontData>)>> = OnceLock::new();
    FONTS.get_or_init(|| {
        pickpic_core::text::ui_fonts()
            .into_iter()
            .enumerate()
            .map(|(i, (bytes, index))| {
                let mut data = FontData::from_owned(bytes);
                data.index = index;
                (format!("system-cjk-{i}"), Arc::new(data))
            })
            .collect()
    })
}

/// egui's own fonts plus system CJK fonts ordered for `locale`.
fn fonts(locale: Locale) -> FontDefinitions {
    let pool = system_fonts();
    let order = pickpic_core::text::ui_font_order(locale);
    let mut fonts = FontDefinitions::default();
    for &idx in &order {
        let (name, data) = &pool[idx];
        fonts.font_data.insert(name.clone(), data.clone());
    }
    if !order.is_empty() {
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            // After the Latin font but before the emoji fonts, whose versions of
            // a few CJK symbols look out of place.
            let list = fonts.families.entry(family).or_default();
            let at = 1.min(list.len());
            for (offset, &idx) in order.iter().enumerate() {
                list.insert(at + offset, pool[idx].0.clone());
            }
        }
    }
    fonts
}

fn apply_theme(ctx: &egui::Context, theme: Theme) {
    let dark = theme == Theme::Dark;
    let grey = |d: u8, l: u8| Color32::from_gray(if dark { d } else { l });
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = if dark { Color32::from_rgb(24, 27, 32) } else { Color32::from_rgb(247, 248, 250) };
    v.window_fill = if dark { Color32::from_rgb(33, 37, 44) } else { Color32::WHITE };
    v.extreme_bg_color = if dark { Color32::from_rgb(16, 18, 22) } else { Color32::WHITE };
    // White fields would not show on white cards.
    v.text_edit_bg_color = (!dark).then_some(Color32::from_rgb(238, 240, 244));
    v.faint_bg_color = if dark { Color32::from_rgb(33, 37, 44) } else { Color32::WHITE };
    v.window_stroke = Stroke::new(1.0, grey(58, 214));
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, ON_ACCENT);
    v.hyperlink_color = if dark { ACCENT } else { Color32::from_rgb(12, 122, 112) };
    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    w.noninteractive.fg_stroke.color = grey(208, 45);
    w.noninteractive.bg_stroke.color = grey(52, 224);
    w.inactive.fg_stroke.color = grey(222, 35);
    let button = if dark { Color32::from_rgb(46, 52, 62) } else { Color32::from_rgb(232, 235, 240) };
    w.inactive.bg_fill = button;
    w.inactive.weak_bg_fill = button;
    let hover = if dark { Color32::from_rgb(59, 67, 80) } else { Color32::from_rgb(219, 224, 232) };
    w.hovered.bg_fill = hover;
    w.hovered.weak_bg_fill = hover;
    w.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.weak_bg_fill = hover;
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);

    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|style| {
        style.visuals = v.clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        // Keeps the scroll bar from covering the edge of the content.
        style.spacing.scroll.floating_allocated_width = 10.0;
        for font in style.text_styles.values_mut() {
            font.size *= 1.08;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Modifiers, PointerButton, Pos2};

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    #[test]
    fn quick_strokes_stay_apart() {
        let (a, b, c) = (pos2(1.0, 1.0), pos2(20.0, 20.0), pos2(50.0, 50.0));
        let moved = Event::PointerMoved;
        let events = vec![moved(a), button(a, true), moved(c), moved(b), button(b, false), moved(c), button(c, true)];
        let parts = one_button_each(events.clone());
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 2, 1, 1, 1]);
        assert_eq!(parts.concat(), events);
        // Without buttons, or without anything, there is one frame as always.
        assert_eq!(one_button_each(vec![moved(a), moved(b)]).len(), 1);
        assert_eq!(one_button_each(Vec::new()).len(), 1);
    }
}
