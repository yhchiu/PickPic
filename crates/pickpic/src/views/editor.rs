//! The annotation editor.

use super::FULL;
use crate::app::Command;
use crate::gui::{Cx, View, ACCENT};
use crate::tasks::Meta;
use egui::{pos2, vec2, Color32, CursorIcon, Event, Key, Modifiers, PointerButton, Pos2, Sense, Stroke, StrokeKind};
use pickpic_core::annotate::{pt, Document, Item, Kind, Pt, Style};
use pickpic_core::config::AfterCapture;
use pickpic_core::figures::{self, Shape, Stamp};
use pickpic_core::i18n::t;
use pickpic_core::{Rect, RgbaImage};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Select,
    Draw(Kind),
    Crop,
}

impl Tool {
    /// Tool, shortcut and tooltip in toolbar order. `shape` and `stamp` are the
    /// ones used last.
    fn all(shape: Kind, stamp: Kind) -> [(Tool, Key, &'static str); 14] {
        use Tool::{Crop, Draw, Select};
        [
            (Select, Key::V, t("Select and move", "選取與移動")),
            (Draw(Kind::Rect), Key::R, t("Rectangle", "矩形")),
            (Draw(Kind::Ellipse), Key::E, t("Ellipse", "橢圓")),
            (Draw(shape), Key::S, t("Shapes", "圖形")),
            (Draw(Kind::Line), Key::L, t("Line", "直線")),
            (Draw(Kind::Arrow), Key::A, t("Arrow", "箭頭")),
            (Draw(Kind::Pen), Key::P, t("Freehand", "手繪")),
            (Draw(Kind::Highlight), Key::H, t("Highlighter", "螢光筆")),
            (Draw(Kind::Text), Key::T, t("Text", "文字")),
            (Draw(Kind::Step), Key::N, t("Numbered step", "步驟編號")),
            (Draw(stamp), Key::M, t("Stamps", "圖章")),
            (Draw(Kind::Blur), Key::B, t("Blur", "模糊")),
            (Draw(Kind::Pixelate), Key::X, t("Pixelate", "馬賽克")),
            (Crop, Key::C, t("Crop", "裁切")),
        ]
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Draw(usize),
    Move { index: usize, last: Pt },
    Handle { index: usize, handle: usize },
    Crop { from: Pt },
    Pan,
}

const PICTURE: u64 = 1;
/// First of the pictures in the galleries.
const SHAPES: u64 = 100;
const STAMPS: u64 = 400;
const CELL: f32 = 40.0;
const PALETTE: [[u8; 3]; 8] = [
    [230, 40, 40],
    [255, 140, 0],
    [255, 221, 51],
    [48, 176, 80],
    [38, 122, 235],
    [150, 70, 210],
    [20, 20, 20],
    [255, 255, 255],
];

pub struct Editor {
    doc: Document,
    meta: Meta,
    tool: Tool,
    style: Style,
    /// Shape and stamp used last, and the words for text stamps.
    shape: Kind,
    stamp: Kind,
    label: &'static str,
    /// Size and colours the gallery pictures were drawn with.
    gallery: Option<(u32, [u8; 3], [u8; 3])>,
    selected: Option<usize>,
    /// Text item being typed.
    typing: Option<usize>,
    drag: Option<Drag>,
    crop: Option<Rect>,
    /// Points per image pixel; `None` fits the window.
    zoom: Option<f32>,
    pan: egui::Vec2,
    stale: bool,
}

impl Editor {
    pub fn new(image: RgbaImage, meta: Meta) -> Self {
        Self {
            doc: Document::new(image),
            meta,
            tool: Tool::Draw(Kind::Rect),
            style: Style::default(),
            shape: Kind::Shape(Shape::default()),
            stamp: Kind::Stamp(Stamp::default()),
            label: figures::labels()[0],
            gallery: None,
            selected: None,
            typing: None,
            drag: None,
            crop: None,
            zoom: None,
            pan: egui::Vec2::ZERO,
            stale: true,
        }
    }

    fn choose(&mut self, tool: Tool) {
        self.finish_typing();
        self.tool = tool;
        match tool {
            Tool::Draw(kind @ Kind::Shape(_)) => self.shape = kind,
            Tool::Draw(kind @ (Kind::Stamp(_) | Kind::Label)) => self.stamp = kind,
            _ => {}
        }
        self.crop = None;
        if tool != Tool::Select {
            self.selected = None;
        }
    }

    fn finish_typing(&mut self) {
        if let Some(index) = self.typing.take() {
            if self.doc.items().get(index).is_some_and(Item::is_degenerate) {
                self.doc.abandon();
                self.selected = None;
            }
            self.stale = true;
        }
    }

    fn undo(&mut self, redo: bool) {
        self.finish_typing();
        self.selected = None;
        if redo {
            self.doc.redo();
        } else {
            self.doc.undo();
        }
        self.stale = true;
    }

    fn apply_crop(&mut self) {
        if let Some(area) = self.crop.take() {
            self.doc.crop(area);
            self.selected = None;
            self.stale = true;
            self.tool = Tool::Select;
        }
    }

    fn export(&mut self) -> Arc<RgbaImage> {
        self.finish_typing();
        Arc::new(self.doc.export())
    }

    /// Runs the given tasks on the edited image.
    fn finish(&mut self, cx: &mut Cx, tasks: AfterCapture) {
        let image = self.export();
        cx.shared.send(Command::Finish(image, self.meta.clone(), tasks));
    }

    fn save(&mut self, cx: &mut Cx) {
        self.finish(cx, AfterCapture { save_file: true, notify: true, ..NOTHING });
    }

    fn copy(&mut self, cx: &mut Cx) {
        self.finish(cx, AfterCapture { copy_image: true, notify: true, ..NOTHING });
    }

    /// Changes the style of new items and, undoably, of the selected one.
    fn restyle(&mut self, change: impl Fn(&mut Style)) {
        change(&mut self.style);
        if let Some(index) = self.selected {
            let mut style = self.doc.items()[index].style.clone();
            change(&mut style);
            if style != self.doc.items()[index].style {
                if self.typing.is_none() {
                    self.doc.checkpoint();
                }
                self.doc.item_mut(index).expect("selected items exist").style = style;
                self.stale = true;
            }
        }
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        if self.typing.is_some() {
            if ui.input(|i| i.key_pressed(Key::Escape) || (i.modifiers.command && i.key_pressed(Key::Enter))) {
                self.finish_typing();
            }
            return;
        }
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let (events, plain) = ui.input(|i| (i.events.clone(), i.modifiers.is_none()));
        if events.iter().any(|e| matches!(e, Event::Copy)) {
            self.copy(cx);
        }
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
            self.undo(true);
        }
        if pressed(Modifiers::COMMAND, Key::Z) {
            self.undo(false);
        }
        if pressed(Modifiers::COMMAND, Key::S) {
            self.save(cx);
        }
        if pressed(Modifiers::COMMAND, Key::Num0) {
            (self.zoom, self.pan) = (None, egui::Vec2::ZERO);
        }
        if pressed(Modifiers::NONE, Key::Enter) {
            self.apply_crop();
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            self.crop = None;
            self.selected = None;
        }
        if let Some(index) = self.selected {
            if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
                self.doc.remove(index);
                self.selected = None;
                self.stale = true;
                return;
            }
            for (key, dx, dy) in [
                (Key::ArrowLeft, -1.0, 0.0),
                (Key::ArrowRight, 1.0, 0.0),
                (Key::ArrowUp, 0.0, -1.0),
                (Key::ArrowDown, 0.0, 1.0),
            ] {
                if pressed(Modifiers::NONE, key) {
                    self.doc.checkpoint();
                    self.doc.item_mut(index).expect("selected items exist").translate(dx, dy);
                    self.stale = true;
                }
            }
        }
        if plain {
            let tools = Tool::all(self.shape, self.stamp);
            if let Some((tool, ..)) = tools.into_iter().find(|(_, key, _)| ui.input(|i| i.key_pressed(*key))) {
                self.choose(tool);
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        self.draw_gallery(ui, cx);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (tool, key, name) in Tool::all(self.shape, self.stamp) {
                let selected = self.tool == tool;
                let (rect, response) = ui.allocate_exact_size(vec2(34.0, 32.0), Sense::click());
                let visuals = ui.style().interact_selectable(&response, selected);
                if selected || response.hovered() {
                    let fill = if selected { ACCENT } else { visuals.weak_bg_fill };
                    ui.painter().rect_filled(rect, 6.0, fill);
                }
                let color = if selected { crate::gui::ON_ACCENT } else { visuals.fg_stroke.color };
                let shape = matches!(tool, Tool::Draw(Kind::Shape(_)));
                let stamp = matches!(tool, Tool::Draw(Kind::Stamp(_) | Kind::Label));
                draw_tool(ui.painter(), rect.shrink(8.0), tool, color);
                if shape || stamp {
                    // A corner mark shows that there is more to choose from.
                    let corner = rect.right_bottom() - vec2(3.0, 3.0);
                    let points = vec![corner, corner - vec2(5.0, 0.0), corner - vec2(0.0, 5.0)];
                    ui.painter().add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
                }
                let response = response.on_hover_text(format!("{name} ({})", key.name()));
                if response.clicked() {
                    self.choose(tool);
                }
                if shape || stamp {
                    let popup = egui::Popup::menu(&response);
                    popup.show(|ui| if shape { self.shape_gallery(ui) } else { self.stamp_gallery(ui) });
                }
            }
            ui.separator();
            if ui.add_enabled(self.doc.can_undo(), egui::Button::new(t("Undo", "復原"))).clicked() {
                self.undo(false);
            }
            if ui.add_enabled(self.doc.can_redo(), egui::Button::new(t("Redo", "重做"))).clicked() {
                self.undo(true);
            }
            ui.separator();
            if ui.button(t("Copy", "複製")).clicked() {
                self.copy(cx);
            }
            if ui.button(t("Save", "儲存")).clicked() {
                self.save(cx);
            }
            if ui.button(t("Save as…", "另存新檔…")).clicked() {
                let image = self.export();
                cx.shared.send(Command::SaveAs(image, self.meta.clone()));
            }
            if ui.button(t("Upload", "上傳")).clicked() {
                self.finish(cx, AfterCapture { upload: true, notify: true, ..NOTHING });
            }
            if ui.button(t("Pin", "釘選")).clicked() {
                self.finish(cx, AfterCapture { pin: true, ..NOTHING });
            }
            let done = egui::Button::new(egui::RichText::new(t("Done", "完成")).color(crate::gui::ON_ACCENT).strong());
            let hint = t("Run the usual after-capture tasks and close", "執行平常的擷取後動作並關閉");
            if ui.add(done.fill(ACCENT)).on_hover_text(hint).clicked() {
                let tasks = AfterCapture { open_editor: false, ..cx.shared.settings.after_capture.clone() };
                self.finish(cx, tasks);
                cx.close = true;
            }
        });
    }

    /// Draws the pictures for the menus when their size or colours change.
    fn draw_gallery(&mut self, ui: &egui::Ui, cx: &mut Cx) {
        let text = ui.visuals().text_color();
        let size = ((CELL - 12.0) * ui.ctx().pixels_per_point()).round() as u32;
        let wanted = (size, [text.r(), text.g(), text.b()], self.style.color);
        if self.gallery == Some(wanted) {
            return;
        }
        for (i, shape) in Shape::all().enumerate() {
            cx.pictures.set(SHAPES + i as u64, Arc::new(Item::preview(Kind::Shape(shape), size, wanted.1)));
        }
        for (i, stamp) in Stamp::all().enumerate() {
            cx.pictures.set(STAMPS + i as u64, Arc::new(Item::preview(Kind::Stamp(stamp), size, wanted.2)));
        }
        self.gallery = Some(wanted);
    }

    /// A grid of pictures; returns the kind that was clicked.
    fn grid(&self, ui: &mut egui::Ui, first: u64, entries: Vec<(Kind, &str)>) -> Option<Kind> {
        let mut chosen = None;
        egui::Grid::new(first).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
            for (i, (kind, name)) in entries.into_iter().enumerate() {
                if i > 0 && i % 8 == 0 {
                    ui.end_row();
                }
                let (rect, response) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                if self.tool == Tool::Draw(kind) {
                    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
                }
                if response.hovered() {
                    ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let id = egui::TextureId::User(first + i as u64);
                ui.painter().image(id, rect.shrink(6.0), FULL, Color32::WHITE);
                if response.on_hover_text(name).clicked() {
                    chosen = Some(kind);
                }
            }
        });
        chosen
    }

    fn shape_gallery(&mut self, ui: &mut egui::Ui) {
        let entries = Shape::all().map(|shape| (Kind::Shape(shape), shape.name())).collect();
        if let Some(kind) = self.grid(ui, SHAPES, entries) {
            self.choose(Tool::Draw(kind));
            ui.close();
        }
        ui.weak(t("Double-click a shape to write in it", "雙擊畫好的圖形可在裡面輸入文字"));
    }

    fn stamp_gallery(&mut self, ui: &mut egui::Ui) {
        let entries = Stamp::all().map(|stamp| (Kind::Stamp(stamp), stamp.name())).collect();
        if let Some(kind) = self.grid(ui, STAMPS, entries) {
            self.choose(Tool::Draw(kind));
            ui.close();
        }
        ui.separator();
        ui.set_max_width(8.0 * (CELL + 2.0));
        ui.horizontal_wrapped(|ui| {
            for label in figures::labels() {
                let chosen = self.tool == Tool::Draw(Kind::Label) && self.label == label;
                if ui.selectable_label(chosen, label).clicked() {
                    self.label = label;
                    self.choose(Tool::Draw(Kind::Label));
                    ui.close();
                }
            }
        });
        ui.weak(t("Double-click a text stamp to change its words", "雙擊蓋好的文字章可修改文字"));
    }

    fn style_bar(&mut self, ui: &mut egui::Ui) {
        let kind = match (self.selected.and_then(|i| self.doc.items().get(i)), self.tool) {
            (Some(item), _) => Some(item.kind),
            (None, Tool::Draw(kind)) => Some(kind),
            _ => None,
        };
        // Show what the controls will change.
        if let Some(item) = self.selected.and_then(|i| self.doc.items().get(i)) {
            self.style = item.style.clone();
        }
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            match kind {
                Some(Kind::Blur | Kind::Pixelate) => {
                    let mut strength = self.style.strength;
                    ui.label(t("Strength", "強度"));
                    if ui.add(egui::Slider::new(&mut strength, 3..=60)).changed() {
                        self.restyle(|s| s.strength = strength);
                    }
                }
                Some(kind) => {
                    if !matches!(kind, Kind::Stamp(stamp) if !stamp.has_ink()) {
                        self.color_controls(ui);
                    }
                    if kind.is_figure() || kind == Kind::Label {
                        self.fill_controls(ui);
                    }
                    if let Kind::Stamp(_) = kind {
                        let mut size = self.style.stamp_size;
                        ui.label(t("Size", "大小"));
                        if ui.add(egui::Slider::new(&mut size, 16.0..=400.0).step_by(1.0)).changed() {
                            self.restyle(|s| s.stamp_size = size);
                        }
                    } else if !kind.is_placed() && kind != Kind::Highlight {
                        let mut width = self.style.width;
                        ui.label(t("Width", "粗細"));
                        if ui.add(egui::Slider::new(&mut width, 1.0..=40.0).step_by(1.0)).changed() {
                            self.restyle(|s| s.width = width);
                        }
                    }
                    let written = |i: usize| self.typing.is_some() || !self.doc.items()[i].text.is_empty();
                    if kind.is_placed() || (kind.is_figure() && self.selected.is_some_and(written)) {
                        let mut size = self.style.font_size;
                        ui.label(t("Text size", "字級"));
                        if ui.add(egui::Slider::new(&mut size, 8.0..=160.0).step_by(1.0)).changed() {
                            self.restyle(|s| s.font_size = size);
                        }
                    }
                }
                None if self.tool == Tool::Crop => {
                    ui.label(t("Drag the area to keep.", "拖曳選取要保留的範圍。"));
                    if self.crop.is_some() && ui.button(t("Apply crop (Enter)", "套用裁切 (Enter)")).clicked() {
                        self.apply_crop();
                    }
                }
                None => {
                    ui.label(t("Click an annotation to change it.", "點選標註即可修改。"));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (w, h) = self.doc.size();
                ui.weak(format!("{w} × {h}"));
                let fit = ui.selectable_label(self.zoom.is_none(), t("Fit", "符合視窗"));
                if fit.on_hover_text("Ctrl+0").clicked() {
                    (self.zoom, self.pan) = (None, egui::Vec2::ZERO);
                }
                if ui.button("100%").clicked() {
                    (self.zoom, self.pan) = (Some(1.0 / ui.ctx().pixels_per_point()), egui::Vec2::ZERO);
                }
            });
        });
    }

    fn color_controls(&mut self, ui: &mut egui::Ui) {
        for color in PALETTE {
            let (rect, response) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            let fill = Color32::from_rgb(color[0], color[1], color[2]);
            ui.painter().circle_filled(rect.center(), 8.5, fill);
            let ring = if self.style.color == color { ACCENT } else { Color32::from_gray(110) };
            let width = if self.style.color == color { 2.5 } else { 1.0 };
            ui.painter().circle_stroke(rect.center(), 10.0, Stroke::new(width, ring));
            if response.clicked() {
                self.recolor(color);
            }
        }
        let mut color = self.style.color;
        if ui.color_edit_button_srgb(&mut color).changed() {
            self.recolor(color);
        }
    }

    /// A shape that is one solid colour stays so.
    fn recolor(&mut self, color: [u8; 3]) {
        self.restyle(|s| {
            if s.fill == Some(s.color) {
                s.fill = Some(color);
            }
            s.color = color;
        });
    }

    fn fill_controls(&mut self, ui: &mut egui::Ui) {
        let mut filled = self.style.fill.is_some();
        if ui.checkbox(&mut filled, t("Fill", "填滿")).changed() {
            self.restyle(|s| s.fill = filled.then_some(s.color));
        }
        if let Some(mut fill) = self.style.fill {
            let button = ui.color_edit_button_srgb(&mut fill);
            if button.on_hover_text(t("Color of the inside", "內部顏色")).changed() {
                self.restyle(|s| s.fill = Some(fill));
            }
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = self.doc.size();
        let size = vec2(w as f32, h as f32);
        let fitted = super::fit(size / ppp, area.shrink(12.0)).width() / size.x;

        if response.hovered() {
            let (factor, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta()));
            if factor != 1.0 {
                let old = self.zoom.unwrap_or(fitted);
                let new = (old * factor).clamp(0.05, 16.0);
                // Keep the point under the pointer in place.
                if let Some(pointer) = response.hover_pos() {
                    let from_center = pointer - area.center() - self.pan;
                    self.pan += from_center * (1.0 - new / old);
                }
                self.zoom = Some(new);
            } else if self.zoom.is_some() {
                self.pan += scroll;
            }
        }
        let zoom = self.zoom.unwrap_or(fitted);
        // Whole physical pixels keep a picture at 100% exact.
        let origin = area.center() + self.pan - size * zoom / 2.0;
        let origin = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);
        let to_image = |p: Pos2| pt((p.x - origin.x) / zoom, (p.y - origin.y) / zoom);
        let to_ui = |p: Pt| pos2(origin.x + p.x * zoom, origin.y + p.y * zoom);

        self.pointer(ui, &response, &to_image, zoom);

        if self.stale || !cx.pictures.has(PICTURE) {
            cx.pictures.set(PICTURE, Arc::new(self.doc.render()));
            self.stale = false;
        }
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
        // The size may just have changed through a crop.
        let (w, h) = self.doc.size();
        let picture = egui::Rect::from_min_size(origin, vec2(w as f32, h as f32) * zoom);
        painter.image(egui::TextureId::User(PICTURE), picture, FULL, Color32::WHITE);

        if let Some(item) = self.selected.and_then(|i| self.doc.items().get(i)) {
            let b = item.bounds();
            let outline = egui::Rect::from_min_max(to_ui(b.min), to_ui(b.max)).expand(3.0);
            painter.rect_stroke(outline, 0.0, Stroke::new(1.0, ACCENT), StrokeKind::Outside);
            for handle in item.handles() {
                painter.circle(to_ui(handle), 5.0, Color32::WHITE, Stroke::new(1.5, ACCENT));
            }
        }
        if let Some(crop) = self.crop {
            let keep = egui::Rect::from_min_max(
                to_ui(pt(crop.x as f32, crop.y as f32)),
                to_ui(pt(crop.right() as f32, crop.bottom() as f32)),
            );
            let shade = Color32::from_black_alpha(140);
            let (p, k) = (picture, keep);
            for part in [
                egui::Rect::from_min_max(p.min, pos2(p.right(), k.top())),
                egui::Rect::from_min_max(pos2(p.left(), k.bottom()), p.max),
                egui::Rect::from_min_max(pos2(p.left(), k.top()), k.left_bottom()),
                egui::Rect::from_min_max(k.right_top(), pos2(p.right(), k.bottom())),
            ] {
                painter.rect_filled(part, 0.0, shade);
            }
            painter.rect_stroke(keep, 0.0, Stroke::new(1.5, ACCENT), StrokeKind::Outside);
        }
        self.text_box(ui, to_ui, zoom);
    }

    fn pointer(&mut self, ui: &egui::Ui, response: &egui::Response, to_image: &dyn Fn(Pos2) -> Pt, zoom: f32) {
        let tolerance = 6.0 / zoom;
        let Some(pointer) = response.interact_pointer_pos().or(response.hover_pos()) else { return };
        let here = to_image(pointer);
        // Drags are recognised late; what counts is where the button went down.
        let origin = ui.input(|i| i.pointer.press_origin()).map_or(here, to_image);
        let handle_at = |doc: &Document, index: usize, p: Pt| {
            let handles = doc.items().get(index).map(Item::handles).unwrap_or_default();
            handles.iter().position(|h| (h.x - p.x).hypot(h.y - p.y) <= tolerance * 1.5)
        };

        if response.drag_started_by(PointerButton::Middle) {
            self.zoom.get_or_insert(zoom);
            self.drag = Some(Drag::Pan);
        }
        if response.drag_started_by(PointerButton::Primary) {
            self.finish_typing();
            let on_handle = self.selected.and_then(|index| Some((index, handle_at(&self.doc, index, origin)?)));
            self.drag = match self.tool {
                _ if on_handle.is_some() => {
                    let (index, handle) = on_handle.expect("checked above");
                    self.doc.checkpoint();
                    Some(Drag::Handle { index, handle })
                }
                Tool::Select => self.doc.hit(origin, tolerance).map(|index| {
                    self.selected = Some(index);
                    self.doc.checkpoint();
                    Drag::Move { index, last: origin }
                }),
                Tool::Crop => Some(Drag::Crop { from: origin }),
                Tool::Draw(kind) if kind.is_placed() => None,
                Tool::Draw(kind) => {
                    let points = if let Kind::Stamp(_) = kind { vec![origin] } else { vec![origin, here] };
                    let index = self.doc.add(Item::new(kind, points, self.style.clone()));
                    self.selected = None;
                    Some(Drag::Draw(index))
                }
            };
            self.stale = true;
        }

        let square = ui.input(|i| i.modifiers.shift);
        // The last movement may arrive together with the release.
        let moving = response.dragged() || response.drag_stopped();
        match self.drag {
            Some(Drag::Pan) => self.pan += response.drag_delta(),
            Some(Drag::Draw(index)) if moving => {
                if let Some(item) = self.doc.item_mut(index) {
                    if item.kind == Kind::Pen {
                        // Every movement counts, or strokes turn angular when
                        // frames are slow.
                        ui.input(|i| {
                            let press = |e: &egui::Event| matches!(e, egui::Event::PointerButton { pressed: true, .. });
                            let start = i.events.iter().rposition(press).map_or(0, |at| at + 1);
                            for event in &i.events[start..] {
                                if let egui::Event::PointerMoved(p) = event {
                                    item.points.push(to_image(*p));
                                }
                            }
                        });
                    } else if let Kind::Stamp(_) = item.kind {
                        // A slight movement while clicking is not a size.
                        let from = item.points[0];
                        if (here.x - from.x).hypot(here.y - from.y) > tolerance * 2.0 {
                            item.drag_handle(0, here);
                        }
                    } else {
                        item.points[1] = if square { constrain(item.kind, item.points[0], here) } else { here };
                    }
                    self.stale = true;
                }
            }
            Some(Drag::Move { index, last }) if moving => {
                if let Some(item) = self.doc.item_mut(index) {
                    item.translate(here.x - last.x, here.y - last.y);
                    self.drag = Some(Drag::Move { index, last: here });
                    self.stale = true;
                }
            }
            Some(Drag::Handle { index, handle }) if moving => {
                if let Some(item) = self.doc.item_mut(index) {
                    item.drag_handle(handle, here);
                    self.stale = true;
                }
            }
            Some(Drag::Crop { from }) if moving => {
                let (w, h) = self.doc.size();
                let px = |p: Pt| (p.x.floor() as i32, p.y.floor() as i32);
                self.crop = Rect::from_corners(px(from), px(here)).intersect(&Rect::new(0, 0, w, h));
            }
            _ => {}
        }
        if response.drag_stopped() {
            if let Some(Drag::Draw(index)) = self.drag {
                if self.doc.items().get(index).is_some_and(Item::is_degenerate) {
                    self.doc.abandon();
                } else {
                    self.selected = Some(index);
                }
                self.stale = true;
            }
            self.drag = None;
        }

        if response.clicked() {
            let was_typing = self.typing.is_some();
            self.finish_typing();
            let is_stamp = |kind| matches!(kind, Kind::Stamp(_) | Kind::Label);
            let hit = self.doc.hit(here, tolerance);
            match self.tool {
                // Clicking a stamp again selects it instead of covering it.
                Tool::Draw(kind) if is_stamp(kind) && hit.is_some_and(|i| is_stamp(self.doc.items()[i].kind)) => {
                    self.selected = hit;
                }
                Tool::Draw(kind) if !was_typing && (kind.is_placed() || matches!(kind, Kind::Stamp(_))) => {
                    let mut item = Item::new(kind, vec![here], self.style.clone());
                    if kind == Kind::Step {
                        item.number = self.doc.next_step();
                    }
                    if kind == Kind::Label {
                        item.text = self.label.to_owned();
                    }
                    let index = self.doc.add(item);
                    self.selected = Some(index);
                    self.typing = (kind == Kind::Text).then_some(index);
                    self.stale = true;
                }
                _ => self.selected = hit,
            }
        }
        if response.double_clicked() {
            let items = self.doc.items();
            let hit = self.doc.hit(here, tolerance).filter(|i| items[*i].kind.has_text());
            let hit = hit.or_else(|| items.iter().rposition(|item| item.encloses(here)));
            if let Some(index) = hit.filter(|_| self.typing.is_none()) {
                self.doc.checkpoint();
                self.selected = Some(index);
                self.typing = Some(index);
            }
        }
        let on_handle = self.selected.is_some_and(|i| handle_at(&self.doc, i, here).is_some());
        ui.ctx().set_cursor_icon(match self.tool {
            _ if on_handle => CursorIcon::Grab,
            Tool::Select if self.doc.hit(here, tolerance).is_some() => CursorIcon::Move,
            Tool::Select => CursorIcon::Default,
            Tool::Draw(Kind::Text) => CursorIcon::Text,
            _ => CursorIcon::Crosshair,
        });
    }

    /// Entry field below the text being typed; the picture shows the result live.
    fn text_box(&mut self, ui: &mut egui::Ui, to_ui: impl Fn(Pt) -> Pos2, zoom: f32) {
        let Some(index) = self.typing else { return };
        let Some(item) = self.doc.items().get(index) else { return };
        let bounds = item.bounds();
        let mut text = item.text.clone();
        let at = to_ui(pt(bounds.min.x, bounds.max.y)) + vec2(0.0, 10.0 * zoom.min(1.0) + 4.0);
        let popup = egui::Area::new(ui.scope_id().with("typing")).order(egui::Order::Foreground).fixed_pos(at);
        popup.constrain(true).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                let hint = t("Type here · Esc to finish", "在此輸入文字 · Esc 完成");
                let field = egui::TextEdit::multiline(&mut text).desired_rows(1).desired_width(260.0).hint_text(hint);
                let response = ui.add(field);
                if !response.has_focus() {
                    response.request_focus();
                }
            });
        });
        if let Some(item) = self.doc.item_mut(index).filter(|item| item.text != text) {
            item.text = text;
            self.stale = true;
        }
    }
}

/// No task at all, as a base for picking single ones.
pub const NOTHING: AfterCapture = AfterCapture {
    open_editor: false,
    save_file: false,
    copy_image: false,
    copy_path: false,
    upload: false,
    pin: false,
    notify: false,
};

/// With Shift: squares and circles, or lines in steps of 45 degrees.
fn constrain(kind: Kind, from: Pt, to: Pt) -> Pt {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if matches!(kind, Kind::Line | Kind::Arrow) {
        let step = std::f32::consts::FRAC_PI_4;
        let (angle, length) = ((dy.atan2(dx) / step).round() * step, dx.hypot(dy));
        return pt(from.x + length * angle.cos(), from.y + length * angle.sin());
    }
    let side = dx.abs().max(dy.abs());
    pt(from.x + side.copysign(dx), from.y + side.copysign(dy))
}

/// Tool symbols are drawn, not taken from a font that may lack them.
fn draw_tool(painter: &egui::Painter, r: egui::Rect, tool: Tool, color: Color32) {
    let line = Stroke::new(1.6, color);
    let at = |x: f32, y: f32| pos2(egui::lerp(r.left()..=r.right(), x), egui::lerp(r.top()..=r.bottom(), y));
    let path = |points: &[(f32, f32)]| {
        painter.line(points.iter().map(|p| at(p.0, p.1)).collect::<Vec<_>>(), line);
    };
    let text = |s: &str| {
        painter.text(r.center(), egui::Align2::CENTER_CENTER, s, egui::FontId::proportional(17.0), color);
    };
    let figure = |id: u64| {
        painter.image(egui::TextureId::User(id), r.expand(3.0), FULL, Color32::WHITE);
    };
    match tool {
        Tool::Select => {
            path(&[
                (0.25, 0.05),
                (0.25, 0.85),
                (0.45, 0.65),
                (0.6, 0.98),
                (0.72, 0.92),
                (0.57, 0.6),
                (0.85, 0.6),
                (0.25, 0.05),
            ]);
        }
        Tool::Crop => {
            path(&[(0.25, 0.0), (0.25, 0.75), (1.0, 0.75)]);
            path(&[(0.0, 0.25), (0.75, 0.25), (0.75, 1.0)]);
        }
        Tool::Draw(kind) => match kind {
            Kind::Rect => {
                painter.rect_stroke(r.shrink2(vec2(0.0, 2.0)), 1.0, line, StrokeKind::Middle);
            }
            Kind::Ellipse => {
                painter.circle_stroke(r.center(), r.height() * 0.48, line);
            }
            Kind::Line => path(&[(0.05, 0.95), (0.95, 0.05)]),
            Kind::Arrow => {
                path(&[(0.05, 0.95), (0.95, 0.05)]);
                path(&[(0.45, 0.05), (0.95, 0.05), (0.95, 0.55)]);
            }
            Kind::Pen => {
                path(&[(0.0, 0.7), (0.15, 0.3), (0.35, 0.25), (0.45, 0.6), (0.6, 0.8), (0.8, 0.6), (1.0, 0.15)])
            }
            Kind::Highlight => {
                painter.rect_filled(r.shrink2(vec2(0.0, 4.5)), 1.0, color.gamma_multiply(0.45));
                path(&[(0.15, 0.5), (0.85, 0.5)]);
            }
            Kind::Shape(shape) => figure(SHAPES + Shape::all().position(|s| s == shape).unwrap_or(0) as u64),
            Kind::Stamp(stamp) => figure(STAMPS + Stamp::all().position(|s| s == stamp).unwrap_or(0) as u64),
            Kind::Label => {
                painter.rect_stroke(r.shrink2(vec2(-1.0, 3.0)), 2.0, line, StrokeKind::Middle);
                path(&[(0.2, 0.5), (0.8, 0.5)]);
            }
            Kind::Text => text("T"),
            Kind::Step => {
                painter.circle_stroke(r.center(), r.height() * 0.5, line);
                painter.text(r.center(), egui::Align2::CENTER_CENTER, "1", egui::FontId::proportional(12.0), color);
            }
            Kind::Blur => {
                for (i, radius) in [0.5, 0.34, 0.18].into_iter().enumerate() {
                    let shade = color.gamma_multiply(0.3 + 0.3 * i as f32);
                    painter.circle_filled(r.center(), r.height() * radius, shade);
                }
            }
            Kind::Pixelate => {
                let cell = r.width() / 4.0;
                for i in 0..16 {
                    let (x, y) = (i % 4, i / 4);
                    let min = r.min + vec2(x as f32, y as f32) * cell;
                    let shade = color.gamma_multiply(if (x + y) % 2 == 0 { 0.95 } else { 0.35 });
                    painter.rect_filled(egui::Rect::from_min_size(min, vec2(cell, cell)), 0.0, shade);
                }
            }
        },
    }
}

impl View for Editor {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        self.shortcuts(ui, cx);
        egui::Panel::top("tools").show(ui, |ui| {
            ui.add_space(6.0);
            self.toolbar(ui, cx);
            self.style_bar(ui);
            ui.add_space(4.0);
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.canvas(ui, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_constrains_boxes_and_lines() {
        assert_eq!(constrain(Kind::Rect, pt(10.0, 10.0), pt(40.0, 0.0)), pt(40.0, -20.0));
        let end = constrain(Kind::Line, pt(0.0, 0.0), pt(100.0, 8.0));
        assert!(end.y.abs() < 0.01 && end.x > 99.0);
    }

    #[test]
    fn shortcuts_are_unique() {
        let all = Tool::all(Kind::Shape(Shape::default()), Kind::Label);
        let mut keys: Vec<_> = all.iter().map(|(_, key, _)| *key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all.len());
    }
}
