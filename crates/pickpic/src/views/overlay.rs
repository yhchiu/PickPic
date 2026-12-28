//! The full-screen region selector: one window per monitor over a frozen
//! picture, all sharing one [`Selection`]. Annotations can be drawn on it before
//! the capture is finished.

use super::annotator::{icon_button, pasted, Annotator, Tool};
use super::FULL;
use crate::app::Command;
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use crate::inside::Inside;
use crate::select::{beside, Outcome, Selector};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, Event, FontId, Key, Modifiers, MouseWheelUnit, Order, PointerButton, Pos2,
    Sense, Stroke, StrokeKind,
};
use pickpic_core::annotate::{pt, Document, Pt};
use pickpic_core::config::{Action, AfterCapture};
use pickpic_core::i18n::t;
use pickpic_core::{spacing, Rect, RgbaImage};
use pickpic_platform::Desktop;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::window::WindowId;

/// How the selector was left.
pub struct Choice {
    /// More than one only for [`Action::Region`].
    pub regions: Vec<Rect>,
    /// What to do with the picture, if not the usual.
    pub tasks: Option<AfterCapture>,
}

/// What the mouse works on until its button is released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Nothing,
    Region,
    Notes,
    /// Toolbar, menus, or a place where nothing happens.
    Controls,
}

/// Turns of the mouse wheel, of which touchpads report small parts.
#[derive(Default)]
struct Wheel {
    turned: f32,
    last: Option<Instant>,
}

impl Wheel {
    /// Whether to go up or down now. Under X11 a wheel without an axis, as with remote
    /// desktops, counts twice: when its button is pressed and when it is released. So
    /// two steps have to be some time apart.
    fn turn(&mut self, steps: f32, now: Instant) -> Option<bool> {
        const APART: Duration = Duration::from_millis(25);
        if self.last.is_some_and(|last| now.duration_since(last) < APART) {
            return None;
        }
        self.turned += steps;
        let up = self.turned > 0.0;
        (self.turned.abs() >= 1.0).then(|| {
            (self.turned, self.last) = (0.0, Some(now));
            up
        })
    }
}

pub struct Selection {
    pub purpose: Action,
    pub desktop: Desktop,
    pub selector: Selector,
    pub magnifier: bool,
    /// Whether to look for edges around the pointer rather than for windows.
    edges: bool,
    /// Looks for the parts of windows, if windows are detected at all.
    inside: Option<Inside>,
    wheel: Wheel,
    /// Drawn on the whole desktop, so they stay where they are when the region
    /// changes. Exists once there is a region.
    pub notes: Option<Annotator>,
    /// The desktop with annotations, and which revision of them.
    picture: Option<(u64, Arc<RgbaImage>)>,
    held: Held,
    /// Whether the mouse worked on a region in this frame.
    region_used: bool,
    /// The window that has the keyboard.
    pub focused: Option<WindowId>,
    /// Size of the toolbar in points, and how far it was dragged in pixels.
    toolbar: egui::Vec2,
    toolbar_shift: egui::Vec2,
    finished: bool,
}

impl Selection {
    pub fn new(purpose: Action, desktop: Desktop, quick: bool, snap: bool, magnifier: bool) -> Self {
        let monitors = desktop.monitors.iter().map(|m| m.rect).collect();
        let windows = if snap { desktop.windows.iter().map(|w| w.rect).collect() } else { Vec::new() };
        let pointer = desktop.cursor.unwrap_or((desktop.area.x, desktop.area.y));
        let mut selector = Selector::new(monitors, windows, quick, pointer);
        selector.multiple = purpose == Action::Region;
        Self {
            purpose,
            desktop,
            selector,
            magnifier,
            edges: false,
            inside: None,
            wheel: Wheel::default(),
            notes: None,
            picture: None,
            held: Held::Nothing,
            region_used: false,
            focused: None,
            toolbar: vec2(TOOLBAR_WIDTH + 20.0, 92.0),
            toolbar_shift: egui::Vec2::ZERO,
            finished: false,
        }
    }

    pub fn color_at(&self, (x, y): (i32, i32)) -> Option<[u8; 3]> {
        let area = &self.desktop.area;
        let p = area.contains(x, y).then(|| self.desktop.image.get_pixel((x - area.x) as u32, (y - area.y) as u32))?;
        Some([p[0], p[1], p[2]])
    }

    /// Whether the result is a picture that can be drawn on.
    fn has_notes(&self) -> bool {
        matches!(self.purpose, Action::Region | Action::PinRegion)
    }

    fn measures(&self) -> bool {
        self.purpose == Action::Ruler
    }

    /// Lets the ruler measure up to the edges around the pointer, or windows.
    pub fn look_for_edges(&mut self, on: bool) {
        self.edges = on && self.measures();
        self.look();
    }

    fn look(&mut self) {
        let (area, (x, y)) = (self.desktop.area, self.selector.pointer);
        let screen = self.desktop.monitor_at(x, y).filter(|_| self.edges && !self.selector.is_adjusting());
        self.selector.found = screen.and_then(|screen| {
            let within = screen.rect.translate(-area.x, -area.y);
            let found = spacing::around(&self.desktop.image, (x - area.x, y - area.y), within)?;
            Some(found.translate(area.x, area.y))
        });
    }

    /// Lets a click take parts of windows. Recordings and the like are about whole
    /// windows, so there it takes the mouse wheel to get to their parts.
    pub fn look_inside(&mut self, inside: Inside, on: bool) {
        if self.purpose == Action::ColorPicker {
            return;
        }
        self.inside = Some(inside);
        let whole = matches!(self.purpose, Action::Record | Action::Scrolling | Action::Ruler);
        self.selector.look_inside(on && !whole);
        if on {
            self.search();
        }
    }

    fn search(&mut self) {
        if let Some(inside) = &mut self.inside {
            inside.search(&self.desktop, self.selector.surfaces(), self.selector.pointer);
        }
    }

    fn fetch_parts(&mut self) {
        for (surface, parts) in self.inside.iter().flat_map(Inside::results) {
            self.selector.found_in(surface, parts);
        }
    }

    /// Takes larger parts, or smaller ones if `steps` is negative.
    fn turn(&mut self, steps: f32) {
        if self.selector.is_adjusting() || self.inside.is_none() {
            return;
        }
        self.search();
        if let Some(larger) = self.wheel.turn(steps, Instant::now()) {
            self.selector.resize_target(larger);
        }
    }

    /// Whether the pointer is being put on an exact pixel.
    fn is_aiming(&self) -> bool {
        !self.selector.is_adjusting() || (self.measures() && self.held == Held::Region)
    }

    /// The annotations, while they can be changed.
    fn annotator(&mut self) -> Option<&mut Annotator> {
        if !self.has_notes() || !self.selector.is_adjusting() {
            return None;
        }
        let image = &self.desktop.image;
        let new = || Annotator::new(Document::new(RgbaImage::clone(image)), Tool::Select, false);
        Some(self.notes.get_or_insert_with(new))
    }

    fn revision(&self) -> u64 {
        self.notes.as_ref().map_or(0, Annotator::revision)
    }

    fn render(&mut self) -> Option<Arc<RgbaImage>> {
        let notes = self.notes.as_mut()?;
        let revision = notes.revision();
        if self.picture.as_ref().is_none_or(|(shown, _)| *shown != revision) {
            self.picture = Some((revision, Arc::new(notes.render())));
        }
        self.picture.as_ref().map(|(_, picture)| picture.clone())
    }

    /// The smallest area with all regions.
    fn extent(&self) -> Rect {
        let current = self.selector.current().unwrap_or_default();
        self.selector.others().iter().fold(current, |all, region| all.union(region))
    }

    /// Where a toolbar of this size goes, and whether it covers the regions.
    fn toolbar_place(&self, size: (u32, u32)) -> Option<(Rect, bool)> {
        let extent = self.extent();
        let monitors = || self.desktop.monitors.iter().map(|m| m.rect);
        let (x, y) = (extent.x + extent.w as i32 / 2, extent.y + extent.h as i32 / 2);
        let home =
            monitors().find(|m| m.contains(x, y)).or_else(|| monitors().find(|m| m.intersect(&extent).is_some()))?;
        let place = beside(extent, size, &[home]).unwrap_or_else(|| {
            let middle = home.x + (home.w as i32 - size.0 as i32) / 2;
            Rect::new(middle, home.bottom() - size.1 as i32 - 12, size.0, size.1)
        });
        let shift = self.toolbar_shift;
        let place = place.translate(shift.x.round() as i32, shift.y.round() as i32).clamp_into(&home);
        Some((place, place.intersect(&extent).is_some()))
    }
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

const BRIGHT: u64 = 1;
const DIM: u64 = 2;
/// Enough for the tools and buttons in one row, and the widest settings in another.
const TOOLBAR_WIDTH: f32 = 786.0;

/// Where things are in one of the windows.
#[derive(Clone, Copy)]
struct Place {
    /// The part of the desktop the window covers, and the picture of all of it.
    area: Rect,
    desktop: Rect,
    /// Pixels per point. The window normally matches the monitor pixel for pixel.
    /// Under Wayland with fractional scaling it may not, so it is measured.
    scale: egui::Vec2,
}

impl Place {
    fn to_screen(self, p: Pos2) -> (i32, i32) {
        (self.area.x + (p.x * self.scale.x).floor() as i32, self.area.y + (p.y * self.scale.y).floor() as i32)
    }

    fn to_ui(self, x: i32, y: i32) -> Pos2 {
        pos2((x - self.area.x) as f32 / self.scale.x, (y - self.area.y) as f32 / self.scale.y)
    }

    fn rect_to_ui(self, rect: Rect) -> egui::Rect {
        egui::Rect::from_min_max(self.to_ui(rect.x, rect.y), self.to_ui(rect.right(), rect.bottom()))
    }

    fn offset(self) -> (f32, f32) {
        ((self.area.x - self.desktop.x) as f32, (self.area.y - self.desktop.y) as f32)
    }

    fn to_picture(self, p: Pos2) -> Pt {
        let (dx, dy) = self.offset();
        pt(p.x * self.scale.x + dx, p.y * self.scale.y + dy)
    }

    fn picture_to_ui(self, p: Pt) -> Pos2 {
        let (dx, dy) = self.offset();
        pos2((p.x - dx) / self.scale.x, (p.y - dy) / self.scale.y)
    }

    /// Points per pixel of the picture.
    fn zoom(self) -> f32 {
        1.0 / self.scale.x
    }
}

pub struct Overlay {
    selection: Rc<RefCell<Selection>>,
    /// The part of the desktop this window covers.
    area: Rect,
    bright: Arc<RgbaImage>,
    dim: Arc<RgbaImage>,
    /// Revision of the annotations in the bright picture.
    shown: u64,
}

impl Overlay {
    pub fn new(selection: Rc<RefCell<Selection>>, area: Rect) -> Self {
        let bright = selection.borrow().desktop.crop(area).unwrap_or_else(|| RgbaImage::new(area.w, area.h));
        let mut dim = bright.clone();
        // Picking a colour needs the true colours everywhere, and what is measured
        // has to be seen well.
        if !matches!(selection.borrow().purpose, Action::ColorPicker | Action::Ruler) {
            for p in dim.as_chunks_mut::<4>().0 {
                p[..3].iter_mut().for_each(|c| *c = (*c as u32 * 140 / 255) as u8);
            }
        }
        Self { selection, area, bright: Arc::new(bright), dim: Arc::new(dim), shown: 0 }
    }

    /// Handles the keyboard and the mouse. The result is how to finish.
    fn input(&self, ui: &egui::Ui, s: &mut Selection, place: Place) -> Option<Option<Choice>> {
        let mut keyboard = true;
        let extent = s.extent();
        let desktop = s.desktop.area;
        if let Some(notes) = s.annotator() {
            keyboard = !notes.shortcuts(ui);
            if let Some(picture) = pasted(ui) {
                let within = extent.translate(-desktop.x, -desktop.y);
                let middle = pt(within.x as f32 + within.w as f32 / 2.0, within.y as f32 + within.h as f32 / 2.0);
                notes.insert(picture, middle, within);
            }
            if keyboard {
                let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
                let save = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
                if copy || save {
                    let tasks = if copy { AfterCapture::copy_only() } else { AfterCapture::save_only() };
                    return finish(s.selector.confirm(), Some(tasks));
                }
            }
        }

        if s.measures() && ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
            return finish(s.selector.confirm(), None);
        }

        let ctx = ui.ctx();
        let menu = egui::Popup::is_any_open(ctx);
        let owner = |s: &mut Selection, p: Pos2| {
            if menu || ctx.layer_id_at(p).is_some_and(|layer| layer.order != Order::Background) {
                return Held::Controls;
            }
            let (x, y) = place.to_screen(p);
            let inside = s.selector.regions().iter().any(|region| region.contains(x, y));
            match s.annotator() {
                Some(notes) if notes.takes(place.to_picture(p), place.zoom()) => {
                    if inside || notes.tool() == Tool::Select {
                        Held::Notes
                    } else {
                        Held::Controls
                    }
                }
                _ => Held::Region,
            }
        };
        let (events, double) =
            ui.input(|i| (i.events.clone(), i.pointer.button_double_clicked(PointerButton::Primary)));
        s.region_used = s.held == Held::Region;
        let mut outcome = feed(&events, s, keyboard, |p| place.to_screen(p), owner);
        let region_used = s.region_used;
        if let Some(notes) = s.annotator().filter(|_| !region_used) {
            // Drags may leave the regions, but not begin outside of them.
            let within = place.rect_to_ui(extent).expand(12.0);
            let response = ui.interact(within, egui::Id::unique("notes"), Sense::click_and_drag());
            notes.pointer(ui, &response, &|p| place.to_picture(p), place.zoom());
        }
        if outcome == Outcome::Continue && double && region_used {
            outcome = s.selector.double_clicked();
        }
        finish(outcome, None)
    }

    /// Shows the annotations of the latest revision.
    fn refresh(&mut self, s: &mut Selection, cx: &mut Cx) {
        if !cx.pictures.has(BRIGHT) {
            cx.pictures.set(BRIGHT, self.bright.clone());
            cx.pictures.set(DIM, self.dim.clone());
        }
        let revision = s.revision();
        if self.shown != revision {
            let Some(mut picture) = s.render() else { return };
            let whole = s.desktop.area;
            if self.area != whole {
                let (x, y) = ((self.area.x - whole.x) as u32, (self.area.y - whole.y) as u32);
                picture = Arc::new(pickpic_core::output::crop(&picture, x, y, self.area.w, self.area.h));
            }
            cx.pictures.set(BRIGHT, picture);
            self.shown = revision;
        }
    }

    fn regions(&self, painter: &egui::Painter, screen: egui::Rect, s: &Selection, place: Place) {
        let resizing = s.notes.as_ref().is_none_or(|notes| notes.tool() == Tool::Select);
        let others = s.selector.others().iter().map(|rect| (*rect, false));
        for (rect, current) in others.chain(s.selector.current().map(|rect| (rect, true))) {
            if let Some(part) = rect.intersect(&self.area) {
                let uv = |x: i32, y: i32| {
                    pos2((x - self.area.x) as f32 / self.area.w as f32, (y - self.area.y) as f32 / self.area.h as f32)
                };
                let source = egui::Rect::from_min_max(uv(part.x, part.y), uv(part.right(), part.bottom()));
                painter.image(egui::TextureId::User(BRIGHT), place.rect_to_ui(part), source, Color32::WHITE);
            }
            let outline = place.rect_to_ui(rect);
            painter.rect_stroke(outline, 0.0, Stroke::new(3.0, Color32::from_black_alpha(110)), StrokeKind::Outside);
            painter.rect_stroke(outline, 0.0, Stroke::new(1.5, ACCENT), StrokeKind::Outside);
            if current && s.selector.is_adjusting() && resizing {
                let (c, h) = (outline.center(), outline);
                for p in [
                    h.left_top(),
                    pos2(c.x, h.top()),
                    h.right_top(),
                    pos2(h.right(), c.y),
                    h.right_bottom(),
                    pos2(c.x, h.bottom()),
                    h.left_bottom(),
                    pos2(h.left(), c.y),
                ] {
                    painter.circle(p, 4.5, Color32::WHITE, Stroke::new(1.5, ACCENT));
                }
            }
            let mut text = format!("{} × {}", rect.w, rect.h);
            let mut gap = 4.0;
            if s.measures() {
                marks(painter, outline, rect, place);
                let (a, b) = if s.selector.is_rising() {
                    (outline.left_bottom(), outline.right_top())
                } else {
                    (outline.left_top(), outline.right_bottom())
                };
                if s.selector.is_adjusting() || s.selector.is_dragging() {
                    painter.line_segment([a, b], Stroke::new(1.0, ACCENT));
                    text = format!("{text} · {}", diagonal(rect));
                }
                gap += MARK;
            }
            // Regions on another monitor are described there.
            if rect.intersect(&self.area).is_none() {
                continue;
            }
            // Label above the selection, or inside when there is no room.
            let above = outline.top() - gap - 24.0 > screen.top();
            let y = if above { outline.top() - gap - 22.0 } else { outline.top() + 6.0 };
            label(painter, pos2(outline.left().max(4.0), y), screen.right(), &text);
        }
    }

    /// Tools and buttons beside the regions. Returns whether they are shown,
    /// possibly on another monitor, and how to finish if a button says so.
    fn toolbar(&self, ui: &egui::Ui, s: &mut Selection, cx: &mut Cx, place: Place) -> (bool, Option<Option<Choice>>) {
        if s.annotator().is_none() {
            return (false, None);
        }
        let size = s.toolbar * place.scale;
        let Some((at, covers)) = s.toolbar_place((size.x as u32, size.y as u32)) else { return (false, None) };
        // Out of the way while the region changes, or something is drawn below.
        if s.held == Held::Region || (covers && s.held == Held::Notes) {
            return (false, None);
        }
        if !self.area.contains(at.x + at.w as i32 / 2, at.y + at.h as i32 / 2) {
            return (true, None);
        }
        let (adding, pin) = (s.selector.is_adding(), s.purpose == Action::PinRegion);
        let Some(notes) = s.annotator() else { return (false, None) };
        let mut clicked = None;
        let area = egui::Area::new(egui::Id::unique("tools")).order(Order::Middle).fixed_pos(place.to_ui(at.x, at.y));
        let shown = area.sense(Sense::drag()).constrain(true).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(TOOLBAR_WIDTH.min(ui.ctx().content_rect().width() - 24.0));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    notes.tool_buttons(ui, cx);
                    ui.separator();
                    notes.undo_buttons(ui);
                    ui.separator();
                    for (button, hint) in [
                        (Button::Cancel, t("Cancel", "取消")),
                        (Button::Edit, t("Continue in the editor", "在編輯器繼續")),
                        (Button::Copy, t("Only copy (Ctrl+C)", "只複製 (Ctrl+C)")),
                        (Button::Save, t("Only save (Ctrl+S)", "只存檔 (Ctrl+S)")),
                    ] {
                        let (rect, response, color) = icon_button(ui, false, true);
                        button.draw(ui.painter(), rect, color);
                        if response.on_hover_text(hint).clicked() {
                            clicked = Some(button);
                        }
                    }
                    ui.add_space(4.0);
                    let name = if pin { t("Pin", "釘選") } else { t("Done", "完成") };
                    let done = egui::Button::new(egui::RichText::new(name).color(ON_ACCENT).strong()).fill(ACCENT);
                    if ui.add(done).on_hover_text(t("Enter", "Enter 鍵")).clicked() {
                        clicked = Some(Button::Done);
                    }
                });
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    ui.style_mut().interaction.selectable_labels = false;
                    if notes.has_selected() || notes.tool() != Tool::Select {
                        notes.style_controls(ui);
                    } else if adding {
                        ui.label(t(
                            "Drag to add another region or choose a tool · Enter to finish · Esc removes the last one",
                            "再拖曳可加選區域，或選一個工具開始標註 · Enter 完成 · Esc 移除最後一個",
                        ));
                    } else {
                        ui.label(t(
                            "Choose a tool to draw, or drag the edges to adjust · Enter to finish · Esc to reselect",
                            "選一個工具開始標註，或拖曳邊框調整範圍 · Enter 完成 · Esc 重新選取",
                        ));
                    }
                });
            });
        });
        s.toolbar = shown.response.rect.size();
        // Its empty parts move it away from what it covers.
        let grip = shown.response.on_hover_cursor(CursorIcon::Grab);
        s.toolbar_shift += grip.drag_delta() * place.scale;
        if grip.drag_stopped() {
            // Not further than it could go.
            let shift = std::mem::take(&mut s.toolbar_shift);
            if let Some((home, _)) = s.toolbar_place((size.x as u32, size.y as u32)) {
                let moved = vec2((at.x - home.x) as f32, (at.y - home.y) as f32);
                s.toolbar_shift = if shift == egui::Vec2::ZERO { shift } else { moved };
            }
        }
        let tasks = match clicked {
            None => return (true, None),
            Some(Button::Cancel) => return (true, Some(None)),
            Some(Button::Edit) => Some(AfterCapture { open_editor: true, ..AfterCapture::NOTHING }),
            Some(Button::Copy) => Some(AfterCapture::copy_only()),
            Some(Button::Save) => Some(AfterCapture::save_only()),
            Some(Button::Done) => None,
        };
        (true, finish(s.selector.confirm(), tasks))
    }

    fn hint(&self, painter: &egui::Painter, screen: egui::Rect, s: &Selection, pointer: Pos2) {
        let hint = match s.purpose {
            Action::ColorPicker => t("Click to copy the color · Esc to cancel", "點一下複製顏色 · Esc 取消").to_owned(),
            Action::Ruler if s.selector.is_adjusting() => t(
                "Enter to copy the size · drag the edges or use the arrows to adjust · Esc to start over",
                "Enter 複製尺寸 · 拖曳邊框或用方向鍵微調 · Esc 重新測量",
            )
            .to_owned(),
            Action::Ruler if s.edges => t(
                "Click to measure up to the edges, or drag · E for windows · M for the magnifier · Esc to close",
                "點一下量到邊緣，或拖曳測量 · E 改為偵測視窗 · M 切換放大鏡 · Esc 關閉",
            )
            .to_owned(),
            Action::Ruler => t(
                "Drag to measure or click a window · E to find edges · M for the magnifier · Esc to close",
                "拖曳測量，或點一下測量視窗 · E 自動偵測邊緣 · M 切換放大鏡 · Esc 關閉",
            )
            .to_owned(),
            _ if s.selector.is_adjusting() => t(
                "Enter or double-click to finish · arrows to nudge · Esc to reselect",
                "Enter 或雙擊完成 · 方向鍵微調 · Esc 重新選取",
            )
            .to_owned(),
            Action::Scrolling => t(
                "Click the window to capture or drag over the part that scrolls · mouse wheel for parts of the window · Esc ends it early",
                "點一下要擷取的視窗，或拖曳選取會捲動的部分 · 滾輪可縮小到視窗的一部分 · 捲動中按 Esc 可提前完成",
            )
            .to_owned(),
            _ => {
                let mut parts = if s.selector.inside {
                    vec![
                        t("Drag to select or click what is marked", "拖曳選取區域，或點一下選取框起的部分"),
                        t("mouse wheel for larger or smaller", "滾輪換大換小"),
                        t("E for windows only", "E 只選視窗"),
                    ]
                } else {
                    vec![t("Drag to select or click a window", "拖曳選取區域，或點一下選取視窗")]
                };
                if s.inside.is_some() && !s.selector.inside {
                    parts.push(t("E for parts of windows", "E 選取視窗的一部分"));
                }
                if s.selector.multiple {
                    parts.push(t("Ctrl for several", "按住 Ctrl 可選多個"));
                }
                if s.has_notes() {
                    parts.push(if s.selector.quick {
                        t("A to draw on it first", "A 選取後先標註")
                    } else {
                        t("A to finish at once", "A 選取後直接完成")
                    });
                }
                parts.push(t("M for the magnifier", "M 切換放大鏡"));
                parts.push(t("Esc to cancel", "Esc 取消"));
                parts.join(" · ")
            }
        };
        // Keep out of the way of the pointer.
        let low = pointer.y < screen.bottom() - 120.0;
        let y = if low { screen.bottom() - 48.0 } else { screen.top() + 24.0 };
        let galley = painter.layout(hint, FontId::proportional(14.0), Color32::WHITE, screen.width() - 60.0);
        let size = galley.size() + vec2(28.0, 14.0);
        let area = egui::Rect::from_center_size(pos2(screen.center().x, y), size);
        painter.rect_filled(area, 8.0, Color32::from_black_alpha(190));
        painter.galley(area.min + vec2(14.0, 7.0), galley, Color32::WHITE);
    }
}

fn finish(outcome: Outcome, tasks: Option<AfterCapture>) -> Option<Option<Choice>> {
    match outcome {
        Outcome::Continue => None,
        Outcome::Cancel => Some(None),
        Outcome::Done(regions) => Some(Some(Choice { regions, tasks })),
    }
}

#[derive(Clone, Copy)]
enum Button {
    Cancel,
    Edit,
    Copy,
    Save,
    Done,
}

impl Button {
    fn draw(self, painter: &egui::Painter, r: egui::Rect, color: Color32) {
        let line = Stroke::new(1.6, color);
        let at = |x: f32, y: f32| r.min + vec2(x, y) * r.size();
        let path = |points: &[(f32, f32)]| {
            painter.line(points.iter().map(|p| at(p.0, p.1)).collect::<Vec<_>>(), line);
        };
        match self {
            Button::Cancel => {
                let line = Stroke::new(1.8, DANGER);
                painter.line_segment([at(0.1, 0.1), at(0.9, 0.9)], line);
                painter.line_segment([at(0.9, 0.1), at(0.1, 0.9)], line);
            }
            Button::Edit => {
                // A sheet and a pencil.
                path(&[(0.5, 0.1), (0.05, 0.1), (0.05, 0.95), (0.9, 0.95), (0.9, 0.55)]);
                path(&[(0.35, 0.68), (0.4, 0.48), (0.85, 0.02), (1.0, 0.17), (0.55, 0.63), (0.35, 0.68)]);
            }
            Button::Copy => {
                path(&[(0.3, 0.7), (0.05, 0.7), (0.05, 0.0), (0.7, 0.0), (0.7, 0.25)]);
                path(&[(0.3, 0.28), (0.95, 0.28), (0.95, 1.0), (0.3, 1.0), (0.3, 0.28)]);
            }
            Button::Save => {
                path(&[(0.05, 0.05), (0.75, 0.05), (0.95, 0.25), (0.95, 0.95), (0.05, 0.95), (0.05, 0.05)]);
                path(&[(0.28, 0.05), (0.28, 0.35), (0.65, 0.35), (0.65, 0.05)]);
                path(&[(0.25, 0.95), (0.25, 0.6), (0.75, 0.6), (0.75, 0.95)]);
            }
            Button::Done => {}
        }
    }
}

/// Applies events in the order they happened. Looking only at the state at the
/// end of a frame would misplace the start of a drag whenever frames are slow
/// enough for several events to share one. `owner` decides what a press is for.
fn feed(
    events: &[Event],
    s: &mut Selection,
    keyboard: bool,
    to_screen: impl Fn(Pos2) -> (i32, i32),
    owner: impl Fn(&mut Selection, Pos2) -> Held,
) -> Outcome {
    let picking = s.purpose == Action::ColorPicker;
    for event in events {
        let outcome = match *event {
            Event::PointerMoved(p) => {
                let (x, y) = to_screen(p);
                s.selector.moved(x, y);
                s.look();
                Outcome::Continue
            }
            Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers } => {
                let (x, y) = to_screen(pos);
                if (x, y) != s.selector.pointer {
                    s.selector.moved(x, y);
                    s.look();
                }
                if !pressed {
                    match std::mem::replace(&mut s.held, Held::Nothing) {
                        Held::Region => s.selector.released(),
                        _ => Outcome::Continue,
                    }
                } else if picking {
                    Outcome::Done(vec![Rect::new(x, y, 1, 1)])
                } else {
                    s.held = owner(s, pos);
                    if s.held == Held::Region {
                        s.region_used = true;
                        if let Some(notes) = &mut s.notes {
                            notes.deselect();
                            s.selector.settled = !notes.is_empty();
                        }
                        s.selector.pressed(modifiers.command);
                    }
                    Outcome::Continue
                }
            }
            Event::PointerButton { button: PointerButton::Secondary, pressed: true, .. } => step_back(s),
            Event::Key { key: Key::Escape, pressed: true, .. } if keyboard => step_back(s),
            Event::Key { key: Key::Enter | Key::Space, pressed: true, .. } if keyboard => s.selector.confirm(),
            Event::Key { key: Key::M, pressed: true, repeat: false, .. }
                if s.measures() || !s.selector.is_adjusting() =>
            {
                s.magnifier = !s.magnifier;
                Outcome::Continue
            }
            Event::Key { key: Key::E, pressed: true, repeat: false, .. }
                if s.measures() && !s.selector.is_adjusting() =>
            {
                s.look_for_edges(!s.edges);
                Outcome::Continue
            }
            Event::Key { key: Key::E, pressed: true, repeat: false, .. }
                if s.inside.is_some() && !s.selector.is_adjusting() =>
            {
                s.selector.look_inside(!s.selector.inside);
                s.search();
                Outcome::Continue
            }
            Event::MouseWheel { unit, delta, .. } => {
                s.turn(match unit {
                    MouseWheelUnit::Point => delta.y / 40.0,
                    MouseWheelUnit::Line | MouseWheelUnit::Page => delta.y,
                });
                Outcome::Continue
            }
            Event::Key { key: Key::A, pressed: true, repeat: false, .. }
                if s.has_notes() && !s.selector.is_adjusting() =>
            {
                s.selector.quick = !s.selector.quick;
                Outcome::Continue
            }
            Event::Key { key, pressed: true, modifiers, .. } if keyboard => {
                let step = if modifiers.ctrl { 10 } else { 1 };
                let (dx, dy) = match key {
                    Key::ArrowLeft => (-step, 0),
                    Key::ArrowRight => (step, 0),
                    Key::ArrowUp => (0, -step),
                    Key::ArrowDown => (0, step),
                    _ => continue,
                };
                s.selector.nudge(dx, dy, modifiers.shift);
                Outcome::Continue
            }
            _ => Outcome::Continue,
        };
        if outcome != Outcome::Continue {
            return outcome;
        }
    }
    Outcome::Continue
}

/// Escape or the right button: leaves a tool or an annotation before a region.
fn step_back(s: &mut Selection) -> Outcome {
    if s.purpose == Action::ColorPicker {
        return Outcome::Cancel;
    }
    if s.annotator().is_some_and(|notes| notes.step_back()) {
        return Outcome::Continue;
    }
    s.selector.back()
}

impl View for Overlay {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let screen = ui.ctx().content_rect();
        let selection = self.selection.clone();
        let s = &mut *selection.borrow_mut();
        let scale = vec2(self.area.w as f32 / screen.width(), self.area.h as f32 / screen.height());
        let place = Place { area: self.area, desktop: s.desktop.area, scale };

        let state = |s: &Selection| {
            let tool = s.notes.as_ref().map(|notes| (notes.tool(), notes.has_selected(), notes.typing_at().is_some()));
            let selector = (s.selector.pointer, s.selector.regions(), s.selector.quick, s.selector.inside);
            (selector, (s.magnifier, s.edges), s.revision(), tool, s.held, s.toolbar_shift)
        };
        s.fetch_parts();
        let before = state(s);
        let mut toolbar = false;
        if !s.finished {
            let mut end = self.input(ui, s, place);
            if end.is_none() {
                (toolbar, end) = self.toolbar(ui, s, cx, place);
            }
            if let Some(choice) = end {
                s.finished = true;
                cx.shared.send(Command::Selected(choice));
            }
            if before != state(s) {
                cx.shared.send(Command::RedrawOverlays(cx.window.id()));
            }
            if s.measures() && s.edges != cx.shared.settings.general.ruler_edges {
                let edges = s.edges;
                cx.shared.settings.general.ruler_edges = edges;
                cx.shared.send(Command::Change(Box::new(move |s| s.general.ruler_edges = edges)));
            }
            // Text goes to the window it is typed in.
            let pressed = ui.input(|i| i.pointer.primary_pressed());
            if pressed && s.focused != Some(cx.window.id()) {
                s.focused = Some(cx.window.id());
                cx.shared.send(Command::FocusOverlay(cx.window.id()));
            }
        }

        self.refresh(s, cx);
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        painter.image(egui::TextureId::User(DIM), screen, FULL, Color32::WHITE);
        let picking = s.purpose == Action::ColorPicker;
        if !picking {
            self.regions(&painter, screen, s, place);
        }
        if let Some(notes) = s.annotator() {
            notes.paint(&painter, |p| place.picture_to_ui(p));
            let typing = notes.typing_at().map(|p| place.picture_to_ui(p));
            if typing.is_some_and(|p| screen.contains(p)) {
                notes.text_box(ui, |p| place.picture_to_ui(p), place.zoom());
            }
        }

        let (px, py) = s.selector.pointer;
        if !self.area.contains(px, py) {
            return;
        }
        let pointer = place.to_ui(px, py);
        if s.is_aiming() {
            let p = pointer + vec2(0.5, 0.5) / scale.x;
            let line = Stroke::new(1.0, Color32::from_white_alpha(90));
            painter.line_segment([pos2(screen.left(), p.y), pos2(screen.right(), p.y)], line);
            painter.line_segment([pos2(p.x, screen.top()), pos2(p.x, screen.bottom())], line);
            if s.magnifier || picking {
                let color = s.color_at((px, py)).unwrap_or_default();
                self.magnifier(&painter, screen, pointer, (px, py), color, egui::TextureId::User(BRIGHT));
            }
        }
        if !toolbar && !s.selector.is_dragging() && s.held != Held::Notes {
            self.hint(&painter, screen, s, pointer);
        }
        self.cursor(ui.ctx(), s, place, pointer);
    }
}

impl Overlay {
    fn cursor(&self, ctx: &egui::Context, s: &mut Selection, place: Place, pointer: Pos2) {
        let (x, y) = s.selector.pointer;
        if ctx.layer_id_at(pointer).is_some_and(|layer| layer.order != Order::Background) {
            return;
        }
        let edges = s.selector.edges_at(x, y);
        let inside = s.selector.regions().iter().any(|region| region.contains(x, y));
        if let Some(notes) = s.annotator().filter(|_| edges.is_none()) {
            if notes.tool() != Tool::Select && !inside {
                return ctx.set_cursor_icon(CursorIcon::Default);
            }
            if notes.takes(place.to_picture(pointer), place.zoom()) {
                // Chosen by the annotations.
                return;
            }
        }
        ctx.set_cursor_icon(match edges {
            Some((h, v)) if h == v => CursorIcon::ResizeNwSe,
            Some((h, v)) if h == -v => CursorIcon::ResizeNeSw,
            Some((0, _)) => CursorIcon::ResizeVertical,
            Some(_) => CursorIcon::ResizeHorizontal,
            None if s.selector.is_adjusting() && inside => CursorIcon::Move,
            None => CursorIcon::Crosshair,
        });
    }

    fn magnifier(
        &self,
        painter: &egui::Painter,
        screen: egui::Rect,
        pointer: Pos2,
        (px, py): (i32, i32),
        color: [u8; 3],
        picture: egui::TextureId,
    ) {
        const CELLS: i32 = 17;
        const CELL: f32 = 8.0;
        let side = CELLS as f32 * CELL;
        let size = vec2(side, side + 44.0);
        // Beside the pointer, flipping at the screen edges.
        let place = |p: f32, extent: f32, end: f32| if p + 24.0 + extent < end { p + 24.0 } else { p - 24.0 - extent };
        let min = pos2(place(pointer.x, size.x, screen.right()), place(pointer.y, size.y, screen.bottom()));
        let frame = egui::Rect::from_min_size(min, size);
        painter.rect_filled(frame.expand(3.0), 6.0, Color32::from_rgb(20, 22, 27));

        let view = egui::Rect::from_min_size(min, vec2(side, side));
        let (w, h) = (self.area.w as f32, self.area.h as f32);
        let left = (px - self.area.x - CELLS / 2) as f32;
        let top = (py - self.area.y - CELLS / 2) as f32;
        let uv = egui::Rect::from_min_max(
            pos2(left / w, top / h),
            pos2((left + CELLS as f32) / w, (top + CELLS as f32) / h),
        );
        painter.image(picture, view, uv, Color32::WHITE);
        let center = egui::Rect::from_min_size(min + vec2(side - CELL, side - CELL) / 2.0, vec2(CELL, CELL));
        painter.rect_stroke(center, 0.0, Stroke::new(2.0, Color32::BLACK), StrokeKind::Outside);
        painter.rect_stroke(center, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);

        let text = FontId::monospace(13.0);
        let swatch = egui::Rect::from_min_size(min + vec2(6.0, side + 7.0), vec2(14.0, 14.0));
        painter.rect_filled(swatch, 3.0, Color32::from_rgb(color[0], color[1], color[2]));
        painter.rect_stroke(swatch, 3.0, Stroke::new(1.0, Color32::from_white_alpha(120)), StrokeKind::Outside);
        let at = min + vec2(28.0, side + 14.0);
        painter.text(at, Align2::LEFT_CENTER, hex(color), text.clone(), Color32::WHITE);
        let at = min + vec2(6.0, side + 33.0);
        painter.text(at, Align2::LEFT_CENTER, format!("X {px}  Y {py}"), text, Color32::from_gray(180));
    }
}

/// Length and angle, for the ruler.
pub fn diagonal(rect: Rect) -> String {
    let (length, degrees) = rect.diagonal();
    format!("{} {length:.1} · {degrees:.1}°", t("diagonal", "對角線"))
}

/// Length of the longest marks of the ruler, in points.
const MARK: f32 = 10.0;

/// Marks along the upper and the left side, every 10, 50 and 100 pixels.
fn marks(painter: &egui::Painter, outline: egui::Rect, rect: Rect, place: Place) {
    let visible = painter.clip_rect();
    let mark = |from: Pos2, direction: egui::Vec2, pixels: u32| {
        let length = match pixels {
            p if p % 100 == 0 => MARK,
            p if p % 50 == 0 => 0.7 * MARK,
            _ => 0.4 * MARK,
        };
        let line = [from, from + direction * length];
        if visible.contains(line[0]) {
            painter.line_segment(line, Stroke::new(3.0, Color32::from_black_alpha(110)));
            painter.line_segment(line, Stroke::new(1.0, Color32::WHITE));
        }
    };
    for x in (0..=rect.w).step_by(10) {
        mark(pos2(outline.left() + x as f32 / place.scale.x, outline.top() - 1.5), vec2(0.0, -1.0), x);
    }
    for y in (0..=rect.h).step_by(10) {
        mark(pos2(outline.left() - 1.5, outline.top() + y as f32 / place.scale.y), vec2(-1.0, 0.0), y);
    }
}

/// Text that ends before `right`.
fn label(painter: &egui::Painter, at: Pos2, right: f32, text: &str) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), ON_ACCENT);
    let size = galley.size() + vec2(14.0, 6.0);
    let at = pos2(at.x.min(right - size.x - 4.0).max(4.0), at.y);
    let area = egui::Rect::from_min_size(at, size);
    painter.rect_filled(area, 4.0, ACCENT);
    painter.galley(at + vec2(7.0, 3.0), galley, ON_ACCENT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;
    use pickpic_platform::Monitor;

    fn selection(purpose: Action) -> Selection {
        let area = Rect::new(-100, 0, 500, 300);
        let monitors = vec![Monitor { rect: area, primary: true }];
        let image = Arc::new(RgbaImage::new(area.w, area.h));
        let desktop = Desktop { area, image, monitors, windows: Vec::new(), active: None, cursor: Some((0, 0)) };
        Selection::new(purpose, desktop, true, true, true)
    }

    fn button(x: f32, y: f32, pressed: bool) -> Event {
        Event::PointerButton { pos: pos2(x, y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn at(p: Pos2) -> (i32, i32) {
        (p.x as i32 - 100, p.y as i32)
    }

    #[test]
    fn places_match_on_a_monitor_beside_the_first() {
        let desktop = Rect::new(-1920, -100, 4480, 1540);
        // Every point has one and a half pixels.
        let place = Place { area: Rect::new(0, 0, 2560, 1440), desktop, scale: vec2(1.5, 1.5) };
        assert_eq!(place.to_screen(pos2(100.0, 200.0)), (150, 300));
        assert_eq!(place.to_ui(150, 300), pos2(100.0, 200.0));
        let p = place.to_picture(pos2(100.0, 200.0));
        assert_eq!(p, pt(2070.0, 400.0));
        assert_eq!(place.picture_to_ui(p), pos2(100.0, 200.0));
    }

    #[test]
    fn the_toolbar_stays_on_the_monitor_of_the_region() {
        let mut s = selection(Action::Region);
        let monitor = |rect, primary| Monitor { rect, primary };
        let (left, right) = (Rect::new(-1000, 0, 1000, 800), Rect::new(0, 0, 1000, 800));
        s.desktop.monitors = vec![monitor(right, true), monitor(left, false)];
        s.selector = Selector::new(vec![right, left], Vec::new(), false, (0, 0));
        let mut choose = |from: (i32, i32), to: (i32, i32)| {
            let moved = |(x, y): (i32, i32)| Event::PointerMoved(pos2(x as f32 + 100.0, y as f32));
            let press = |(x, y): (i32, i32), down| button(x as f32 + 100.0, y as f32, down);
            let events = [moved(from), press(from, true), moved(to), press(to, false)];
            feed(&events, &mut s, true, at, |_, _| Held::Region);
            s.toolbar_place((600, 90)).unwrap()
        };
        assert_eq!(choose((-900, 100), (-501, 299)), (Rect::new(-900, 310, 600, 90), false));
        // One that fills the monitor has it inside rather than on the other.
        assert_eq!(choose((0, 0), (999, 799)), (Rect::new(200, 698, 600, 90), true));
    }

    #[test]
    fn escape_leaves_a_tool_before_the_region() {
        let mut s = selection(Action::Region);
        s.selector.quick = false;
        let drag = [button(110.0, 20.0, true), Event::PointerMoved(pos2(209.0, 69.0)), button(209.0, 69.0, false)];
        feed(&drag, &mut s, true, at, |_, _| Held::Region);
        s.annotator().unwrap().choose(Tool::Draw(pickpic_core::annotate::Kind::Rect));
        let mut escape = || {
            let key = Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let outcome = feed(&[key], &mut s, true, at, |_, _| Held::Region);
            (outcome, s.selector.is_adjusting(), s.notes.as_ref().unwrap().tool() == Tool::Select)
        };
        assert_eq!(escape(), (Outcome::Continue, true, true));
        assert_eq!(escape(), (Outcome::Continue, false, true));
        assert_eq!(escape(), (Outcome::Cancel, false, true));
    }

    #[test]
    fn small_turns_of_the_wheel_add_up_and_double_ones_do_not() {
        let (mut wheel, begin) = (Wheel::default(), Instant::now());
        let mut turn = |steps, ms| wheel.turn(steps, begin + Duration::from_millis(ms));
        assert_eq!(
            [turn(1.0, 0), turn(1.0, 1), turn(1.0, 100), turn(-1.0, 200)],
            [Some(true), None, Some(true), Some(false)]
        );
        assert_eq!([turn(0.4, 300), turn(0.4, 310), turn(0.4, 320), turn(0.4, 350)], [None, None, Some(true), None]);
    }

    #[test]
    fn the_wheel_needs_the_detection_of_windows() {
        let mut s = selection(Action::Region);
        s.turn(1.0);
        assert!(s.wheel.last.is_none());
        assert_eq!(s.selector.current(), Some(s.desktop.area));
    }

    /// Happens on slow machines, where a whole drag fits into one frame.
    #[test]
    fn a_drag_within_one_frame_keeps_its_exact_corners() {
        let moved = |x, y| Event::PointerMoved(pos2(x, y));
        let events = [
            moved(110.0, 20.0),
            button(110.0, 20.0, true),
            moved(200.0, 90.0),
            moved(209.0, 69.0),
            button(209.0, 69.0, false),
        ];
        let outcome = feed(&events, &mut selection(Action::Region), true, at, |_, _| Held::Region);
        assert_eq!(outcome, Outcome::Done(vec![Rect::new(10, 20, 100, 50)]));
    }

    #[test]
    fn picking_uses_the_place_of_the_click() {
        let events = [button(150.0, 30.0, true), Event::PointerMoved(pos2(300.0, 200.0))];
        assert_eq!(
            feed(&events, &mut selection(Action::ColorPicker), true, at, |_, _| Held::Region),
            Outcome::Done(vec![Rect::new(50, 30, 1, 1)])
        );
    }
}
