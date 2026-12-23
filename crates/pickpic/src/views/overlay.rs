//! The full-screen region selector: one window per monitor over a frozen
//! picture, all sharing one [`Selection`].

use super::FULL;
use crate::app::Command;
use crate::gui::{Cx, View, ACCENT, ON_ACCENT};
use crate::select::{Outcome, Selector};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Event, FontId, Key, PointerButton, Pos2, Stroke, StrokeKind};
use pickpic_core::config::Action;
use pickpic_core::i18n::t;
use pickpic_core::{Rect, RgbaImage};
use pickpic_platform::Desktop;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub struct Selection {
    pub purpose: Action,
    pub desktop: Desktop,
    pub selector: Selector,
    pub magnifier: bool,
    finished: bool,
}

impl Selection {
    pub fn new(purpose: Action, desktop: Desktop, quick: bool, snap: bool, magnifier: bool) -> Self {
        let monitors = desktop.monitors.iter().map(|m| m.rect).collect();
        let windows = if snap { desktop.windows.iter().map(|w| w.rect).collect() } else { Vec::new() };
        let pointer = desktop.cursor.unwrap_or((desktop.area.x, desktop.area.y));
        let mut selector = Selector::new(monitors, windows, quick, pointer);
        selector.multiple = purpose == Action::Region;
        Self { purpose, desktop, selector, magnifier, finished: false }
    }

    pub fn color_at(&self, (x, y): (i32, i32)) -> Option<[u8; 3]> {
        let area = &self.desktop.area;
        let p = area.contains(x, y).then(|| self.desktop.image.get_pixel((x - area.x) as u32, (y - area.y) as u32))?;
        Some([p[0], p[1], p[2]])
    }
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

const BRIGHT: u64 = 1;
const DIM: u64 = 2;

pub struct Overlay {
    selection: Rc<RefCell<Selection>>,
    /// The part of the desktop this window covers.
    area: Rect,
    bright: Arc<RgbaImage>,
    dim: Arc<RgbaImage>,
}

impl Overlay {
    pub fn new(selection: Rc<RefCell<Selection>>, area: Rect) -> Self {
        let bright = selection.borrow().desktop.crop(area).unwrap_or_else(|| RgbaImage::new(area.w, area.h));
        let mut dim = bright.clone();
        // Picking a colour needs the true colours everywhere.
        if selection.borrow().purpose != Action::ColorPicker {
            for p in dim.as_chunks_mut::<4>().0 {
                p[..3].iter_mut().for_each(|c| *c = (*c as u32 * 140 / 255) as u8);
            }
        }
        Self { selection, area, bright: Arc::new(bright), dim: Arc::new(dim) }
    }

    fn input(&self, ui: &egui::Ui, s: &mut Selection, scale: Pos2) -> Outcome {
        let to_screen =
            |p: Pos2| (self.area.x + (p.x * scale.x).floor() as i32, self.area.y + (p.y * scale.y).floor() as i32);
        ui.input(|i| match feed(&i.events, s, to_screen) {
            Outcome::Continue if i.pointer.button_double_clicked(PointerButton::Primary) => s.selector.double_clicked(),
            outcome => outcome,
        })
    }
}

/// Applies events in the order they happened. Looking only at the state at the
/// end of a frame would misplace the start of a drag whenever frames are slow
/// enough for several events to share one.
fn feed(events: &[Event], s: &mut Selection, to_screen: impl Fn(Pos2) -> (i32, i32)) -> Outcome {
    let picking = s.purpose == Action::ColorPicker;
    for event in events {
        let outcome = match *event {
            Event::PointerMoved(p) => {
                let (x, y) = to_screen(p);
                s.selector.moved(x, y);
                Outcome::Continue
            }
            Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers } => {
                let (x, y) = to_screen(pos);
                if (x, y) != s.selector.pointer {
                    s.selector.moved(x, y);
                }
                match pressed {
                    true if picking => Outcome::Done(vec![Rect::new(x, y, 1, 1)]),
                    true => {
                        s.selector.pressed(modifiers.command);
                        Outcome::Continue
                    }
                    false => s.selector.released(),
                }
            }
            Event::PointerButton { button: PointerButton::Secondary, pressed: true, .. }
            | Event::Key { key: Key::Escape, pressed: true, .. } => {
                if picking {
                    Outcome::Cancel
                } else {
                    s.selector.back()
                }
            }
            Event::Key { key: Key::Enter | Key::Space, pressed: true, .. } => s.selector.confirm(),
            Event::Key { key: Key::M, pressed: true, repeat: false, .. } => {
                s.magnifier = !s.magnifier;
                Outcome::Continue
            }
            Event::Key { key, pressed: true, modifiers, .. } => {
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

impl View for Overlay {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let screen = ui.ctx().content_rect();
        // The window normally matches the monitor pixel for pixel. Under Wayland
        // with fractional scaling it may not, so measure instead of assuming.
        let scale = pos2(self.area.w as f32 / screen.width(), self.area.h as f32 / screen.height());
        let mut selection = self.selection.borrow_mut();
        let s = &mut *selection;
        let before = (s.selector.pointer, s.selector.current(), s.magnifier);
        if !s.finished {
            let outcome = self.input(ui, s, scale);
            let result = match outcome {
                Outcome::Continue => None,
                Outcome::Cancel => Some(None),
                Outcome::Done(regions) => Some(Some(regions)),
            };
            if let Some(result) = result {
                s.finished = true;
                cx.shared.send(Command::Selected(result));
            }
            if before != (s.selector.pointer, s.selector.current(), s.magnifier) {
                cx.shared.send(Command::RedrawOverlays(cx.window.id()));
            }
        }

        if !cx.pictures.has(BRIGHT) {
            cx.pictures.set(BRIGHT, self.bright.clone());
            cx.pictures.set(DIM, self.dim.clone());
        }
        let (bright, dim) = (egui::TextureId::User(BRIGHT), egui::TextureId::User(DIM));
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        painter.image(dim, screen, FULL, Color32::WHITE);

        let to_ui = |x: i32, y: i32| pos2((x - self.area.x) as f32 / scale.x, (y - self.area.y) as f32 / scale.y);
        let picking = s.purpose == Action::ColorPicker;
        let (px, py) = s.selector.pointer;
        let here = self.area.contains(px, py);

        let current = s.selector.current().filter(|_| !picking);
        let others = s.selector.others().iter().map(|rect| (*rect, false));
        for (rect, current) in others.chain(current.map(|rect| (rect, true))) {
            if let Some(part) = rect.intersect(&self.area) {
                let uv = |x: i32, y: i32| {
                    pos2((x - self.area.x) as f32 / self.area.w as f32, (y - self.area.y) as f32 / self.area.h as f32)
                };
                let area = egui::Rect::from_min_max(to_ui(part.x, part.y), to_ui(part.right(), part.bottom()));
                let source = egui::Rect::from_min_max(uv(part.x, part.y), uv(part.right(), part.bottom()));
                painter.image(bright, area, source, Color32::WHITE);
            }
            let outline = egui::Rect::from_min_max(to_ui(rect.x, rect.y), to_ui(rect.right(), rect.bottom()));
            painter.rect_stroke(outline, 0.0, Stroke::new(3.0, Color32::from_black_alpha(110)), StrokeKind::Outside);
            painter.rect_stroke(outline, 0.0, Stroke::new(1.5, ACCENT), StrokeKind::Outside);
            if current && s.selector.is_adjusting() {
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
            // Label above the selection, or inside when there is no room.
            let above = outline.top() - 28.0 > screen.top();
            let at = pos2(outline.left().max(4.0), if above { outline.top() - 26.0 } else { outline.top() + 6.0 });
            label(&painter, at, &format!("{} × {}", rect.w, rect.h));
        }

        if here && !s.selector.is_adjusting() {
            let p = to_ui(px, py) + vec2(0.5, 0.5) / scale.x;
            let line = Stroke::new(1.0, Color32::from_white_alpha(90));
            painter.line_segment([pos2(screen.left(), p.y), pos2(screen.right(), p.y)], line);
            painter.line_segment([pos2(p.x, screen.top()), pos2(p.x, screen.bottom())], line);
        }
        if here && (s.magnifier || picking) && !s.selector.is_adjusting() {
            let color = s.color_at((px, py)).unwrap_or_default();
            self.magnifier(&painter, screen, to_ui(px, py), (px, py), color, bright);
        }
        if here && !s.selector.is_dragging() {
            let hint = match (picking, s.selector.is_adjusting()) {
                (true, _) => t("Click to copy the color · Esc to cancel", "點一下複製顏色 · Esc 取消"),
                (_, true) if s.selector.is_adding() => t(
                    "Drag to add another region · Enter to finish · Esc removes the last one",
                    "再拖曳可加選區域 · Enter 完成 · Esc 移除最後一個",
                ),
                (_, true) => t(
                    "Enter or double-click to finish · arrows to nudge · Esc to reselect",
                    "Enter 或雙擊完成 · 方向鍵微調 · Esc 重新選取",
                ),
                _ if s.purpose == Action::Scrolling => t(
                    "Click the window to capture or drag over the part that scrolls · Esc ends it early",
                    "點一下要擷取的視窗，或拖曳選取會捲動的部分 · 捲動中按 Esc 可提前完成",
                ),
                _ if s.selector.multiple => t(
                    "Drag to select · click for a window · Ctrl for several · M toggles the magnifier · Esc to cancel",
                    "拖曳選取區域 · 點一下選取視窗 · 按住 Ctrl 可選多個 · M 切換放大鏡 · Esc 取消",
                ),
                _ => t(
                    "Drag to select · click for a window · M toggles the magnifier · Esc to cancel",
                    "拖曳選取區域 · 點一下選取視窗 · M 切換放大鏡 · Esc 取消",
                ),
            };
            // Keep out of the way of the pointer.
            let low = to_ui(px, py).y < screen.bottom() - 120.0;
            let y = if low { screen.bottom() - 48.0 } else { screen.top() + 24.0 };
            let galley = painter.layout_no_wrap(hint.to_owned(), FontId::proportional(14.0), Color32::WHITE);
            let size = galley.size() + vec2(28.0, 14.0);
            let area = egui::Rect::from_center_size(pos2(screen.center().x, y), size);
            painter.rect_filled(area, 8.0, Color32::from_black_alpha(190));
            painter.galley(area.min + vec2(14.0, 7.0), galley, Color32::WHITE);
        }

        ui.ctx().set_cursor_icon(match s.selector.edges_at(px, py) {
            Some((h, v)) if h == v => CursorIcon::ResizeNwSe,
            Some((h, v)) if h == -v => CursorIcon::ResizeNeSw,
            Some((0, _)) => CursorIcon::ResizeVertical,
            Some(_) => CursorIcon::ResizeHorizontal,
            None if s.selector.is_adjusting() && s.selector.current().is_some_and(|r| r.contains(px, py)) => {
                CursorIcon::Move
            }
            None => CursorIcon::Crosshair,
        });
    }
}

impl Overlay {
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

fn label(painter: &egui::Painter, at: Pos2, text: &str) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), ON_ACCENT);
    let area = egui::Rect::from_min_size(at, galley.size() + vec2(14.0, 6.0));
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
        let image = RgbaImage::new(area.w, area.h);
        let desktop = Desktop { area, image, monitors, windows: Vec::new(), active: None, cursor: Some((0, 0)) };
        Selection::new(purpose, desktop, true, true, true)
    }

    fn button(x: f32, y: f32, pressed: bool) -> Event {
        Event::PointerButton { pos: pos2(x, y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn at(p: Pos2) -> (i32, i32) {
        (p.x as i32 - 100, p.y as i32)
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
        let outcome = feed(&events, &mut selection(Action::Region), at);
        assert_eq!(outcome, Outcome::Done(vec![Rect::new(10, 20, 100, 50)]));
    }

    #[test]
    fn picking_uses_the_place_of_the_click() {
        let events = [button(150.0, 30.0, true), Event::PointerMoved(pos2(300.0, 200.0))];
        assert_eq!(
            feed(&events, &mut selection(Action::ColorPicker), at),
            Outcome::Done(vec![Rect::new(50, 30, 1, 1)])
        );
    }
}
