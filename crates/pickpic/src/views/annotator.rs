//! Drawing annotations with the mouse, wherever the picture is shown.

use super::FULL;
use crate::gui::{Cx, ACCENT, ON_ACCENT};
use egui::{pos2, vec2, Color32, CursorIcon, Key, Modifiers, PointerButton, Pos2, Sense, Stroke, StrokeKind};
use pickpic_core::annotate::{pt, Document, Item, Kind, Pt, Style};
use pickpic_core::figures::{self, Shape, Stamp};
use pickpic_core::i18n::t;
use pickpic_core::numbering::Numbering;
use pickpic_core::{Rect, RgbaImage};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Draw(Kind),
    /// These two are left to the view, since they change the picture as a whole.
    Crop,
    CutOut,
}

impl Tool {
    /// Tool, shortcut and tooltip in toolbar order. `shape` and `stamp` are the
    /// ones used last.
    fn all(shape: Kind, stamp: Kind) -> [(Tool, Key, &'static str); 18] {
        use Tool::{Crop, CutOut, Draw, Select};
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
            (Draw(Kind::Erase), Key::D, t("Smart eraser", "智慧橡皮擦")),
            (Draw(Kind::Magnify), Key::G, t("Magnifying glass", "放大鏡")),
            (Draw(Kind::Spotlight), Key::O, t("Spotlight", "聚光燈")),
            (Crop, Key::C, t("Crop", "裁切")),
            (CutOut, Key::U, t("Cut out a strip", "剪掉中段")),
        ]
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Draw(usize),
    Move { index: usize, last: Pt },
    Handle { index: usize, handle: usize },
}

/// How far beside an item a click still counts, in points.
const TOLERANCE: f32 = 6.0;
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

pub struct Annotator {
    doc: Document,
    tool: Tool,
    style: Style,
    /// Shape and stamp used last, and the words for text stamps.
    shape: Kind,
    stamp: Kind,
    label: &'static str,
    selected: Option<usize>,
    /// Text item being typed.
    typing: Option<usize>,
    drag: Option<Drag>,
    revision: u64,
    /// Whether to offer the tools that change the picture as a whole.
    reshaping: bool,
}

impl Annotator {
    pub fn new(doc: Document, tool: Tool, reshaping: bool) -> Self {
        Self {
            doc,
            tool,
            style: Style::default(),
            shape: Kind::Shape(Shape::default()),
            stamp: Kind::Stamp(Stamp::default()),
            label: figures::labels()[0],
            selected: None,
            typing: None,
            drag: None,
            revision: 0,
            reshaping,
        }
    }

    pub fn into_document(mut self) -> Document {
        self.finish_typing();
        self.doc
    }

    pub fn is_empty(&self) -> bool {
        self.doc.items().is_empty()
    }

    /// Whether the mouse would do something here, rather than nothing.
    pub fn takes(&self, p: Pt, zoom: f32) -> bool {
        let tolerance = TOLERANCE / zoom;
        self.tool != Tool::Select || self.handle_at(p, tolerance).is_some() || self.doc.hit(p, tolerance).is_some()
    }

    /// Whether an item is selected.
    pub fn has_selected(&self) -> bool {
        self.selected.is_some()
    }

    /// Where text is being typed.
    pub fn typing_at(&self) -> Option<Pt> {
        Some(self.doc.items().get(self.typing?)?.bounds().min)
    }

    /// Leaves what is going on, one step at a time. Returns false if there is
    /// nothing to leave.
    pub fn step_back(&mut self) -> bool {
        if self.typing.is_some() {
            self.finish_typing();
        } else if self.selected.is_some() {
            self.selected = None;
        } else if self.tool != Tool::Select {
            self.choose(Tool::Select);
        } else {
            return false;
        }
        true
    }

    pub fn deselect(&mut self) {
        self.finish_typing();
        self.selected = None;
    }

    fn tools(&self) -> impl Iterator<Item = (Tool, Key, &'static str)> {
        let reshaping = self.reshaping;
        let all = Tool::all(self.shape, self.stamp).into_iter();
        all.filter(move |(tool, ..)| reshaping || !matches!(tool, Tool::Crop | Tool::CutOut))
    }

    /// Size of the picture.
    pub fn size(&self) -> (u32, u32) {
        self.doc.size()
    }

    /// Changes whenever the picture does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn render(&mut self) -> RgbaImage {
        self.doc.render()
    }

    pub fn export(&mut self) -> RgbaImage {
        self.finish_typing();
        self.doc.export()
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn choose(&mut self, tool: Tool) {
        self.finish_typing();
        self.tool = tool;
        match tool {
            Tool::Draw(kind @ Kind::Shape(_)) => self.shape = kind,
            Tool::Draw(kind @ (Kind::Stamp(_) | Kind::Label)) => self.stamp = kind,
            _ => {}
        }
        if tool != Tool::Select {
            self.selected = None;
        }
    }

    /// For changes to the picture as a whole.
    pub fn reshape(&mut self, change: impl FnOnce(&mut Document)) {
        self.finish_typing();
        change(&mut self.doc);
        self.selected = None;
        self.revision += 1;
        self.tool = Tool::Select;
    }

    /// Puts a picture on top, around `center` but `within` an area.
    pub fn insert(&mut self, picture: RgbaImage, center: Pt, within: Rect) {
        self.choose(Tool::Select);
        self.selected = Some(self.doc.add(Item::image(picture, center, within)));
        self.revision += 1;
    }

    fn finish_typing(&mut self) {
        if let Some(index) = self.typing.take() {
            if self.doc.items().get(index).is_some_and(Item::is_degenerate) {
                self.doc.abandon();
                self.selected = None;
            }
            self.revision += 1;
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
        self.revision += 1;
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
                self.revision += 1;
            }
        }
    }

    // ---- Keyboard ----

    /// Returns whether the keyboard is taken by a text field.
    pub fn shortcuts(&mut self, ui: &egui::Ui) -> bool {
        if self.typing.is_some() {
            if ui.input(|i| i.key_pressed(Key::Escape) || (i.modifiers.command && i.key_pressed(Key::Enter))) {
                self.finish_typing();
            }
            return true;
        }
        if ui.ctx().egui_wants_keyboard_input() {
            return true;
        }
        let plain = ui.input(|i| i.modifiers.is_none());
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
            self.undo(true);
        }
        if pressed(Modifiers::COMMAND, Key::Z) {
            self.undo(false);
        }
        if let Some(index) = self.selected {
            if pressed(Modifiers::NONE, Key::Escape) {
                self.selected = None;
                return false;
            }
            if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
                self.doc.remove(index);
                self.selected = None;
                self.revision += 1;
                return false;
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
                    self.revision += 1;
                }
            }
        }
        if plain {
            let chosen = self.tools().find(|(_, key, _)| ui.input(|i| i.key_pressed(*key)));
            if let Some((tool, ..)) = chosen {
                self.choose(tool);
            }
        }
        false
    }

    // ---- Controls ----

    pub fn tool_buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        self.draw_gallery(ui, cx);
        for (tool, key, name) in self.tools() {
            let (rect, response, color) = icon_button(ui, self.tool == tool, true);
            let shape = matches!(tool, Tool::Draw(Kind::Shape(_)));
            let stamp = matches!(tool, Tool::Draw(Kind::Stamp(_) | Kind::Label));
            draw_tool(ui.painter(), rect, tool, color);
            if shape || stamp {
                // A corner mark shows that there is more to choose from.
                let corner = rect.right_bottom() + vec2(4.0, 4.0);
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
    }

    pub fn undo_buttons(&mut self, ui: &mut egui::Ui) {
        for (redo, possible, hint) in [
            (false, self.doc.can_undo(), t("Undo (Ctrl+Z)", "復原 (Ctrl+Z)")),
            (true, self.doc.can_redo(), t("Redo (Ctrl+Y)", "重做 (Ctrl+Y)")),
        ] {
            let (rect, response, color) = icon_button(ui, false, possible);
            draw_undo(ui.painter(), rect, redo, color);
            if response.on_hover_text(hint).clicked() && possible {
                self.undo(redo);
            }
        }
    }

    /// Draws the pictures for the menus when their size or colours change.
    fn draw_gallery(&mut self, ui: &egui::Ui, cx: &mut Cx) {
        let text = ui.visuals().text_color();
        let size = ((CELL - 12.0) * ui.ctx().pixels_per_point()).round() as u32;
        let wanted = (size, [text.r(), text.g(), text.b()], self.style.color);
        // Every window has pictures of its own.
        let id = egui::Id::unique("gallery");
        if ui.data(|d| d.get_temp(id)) == Some(wanted) {
            return;
        }
        for (i, shape) in Shape::all().enumerate() {
            cx.pictures.set(SHAPES + i as u64, Arc::new(Item::preview(Kind::Shape(shape), size, wanted.1)));
        }
        for (i, stamp) in Stamp::all().enumerate() {
            cx.pictures.set(STAMPS + i as u64, Arc::new(Item::preview(Kind::Stamp(stamp), size, wanted.2)));
        }
        ui.data_mut(|d| d.insert_temp(id, wanted));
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

    /// Controls for the selected item or else the tool.
    pub fn style_controls(&mut self, ui: &mut egui::Ui) {
        let kind = match (self.selected.and_then(|i| self.doc.items().get(i)), self.tool) {
            (Some(item), _) => item.kind,
            (None, Tool::Draw(kind)) => kind,
            _ => {
                ui.label(t("Click an annotation to change it.", "點選標註即可修改。"));
                return;
            }
        };
        // Show what the controls will change.
        if let Some(item) = self.selected.and_then(|i| self.doc.items().get(i)) {
            self.style = item.style.clone();
        }
        match kind {
            Kind::Blur | Kind::Pixelate => {
                let mut strength = self.style.strength;
                ui.label(t("Strength", "強度"));
                if ui.add(egui::Slider::new(&mut strength, 3..=60)).changed() {
                    self.restyle(|s| s.strength = strength);
                }
                return;
            }
            Kind::Erase => {
                let hint = t(
                    "Drag around what should disappear; the colors around it cover it.",
                    "拖曳框住要抹掉的內容，會用周圍的顏色蓋過。",
                );
                ui.label(hint);
                return;
            }
            Kind::Spotlight => {
                let mut dark = self.style.dark;
                ui.label(t("Darkness around it", "周圍變暗"));
                if ui.add(egui::Slider::new(&mut dark, 10..=95).suffix(" %")).changed() {
                    self.style.dark = dark;
                    self.doc.darken(dark);
                    self.revision += 1;
                }
                return;
            }
            Kind::Image => {
                ui.label(t("Drag a corner to change its size.", "拖曳角落可調整大小。"));
                return;
            }
            _ => {}
        }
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
        if kind == Kind::Magnify {
            let mut times = self.style.times;
            ui.label(t("Enlarge", "放大"));
            if ui.add(egui::Slider::new(&mut times, 1.5..=8.0).step_by(0.5).suffix("×")).changed() {
                self.restyle(|s| s.times = times);
            }
        }
        if kind == Kind::Step {
            self.numbering_controls(ui);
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

    fn numbering_controls(&mut self, ui: &mut egui::Ui) {
        for numbering in Numbering::ALL {
            if ui.selectable_label(self.style.numbering == numbering, numbering.format(1)).clicked() {
                self.style.numbering = numbering;
                if let Some(index) = self.selected {
                    self.doc.renumber(index, numbering);
                    self.revision += 1;
                }
            }
        }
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

    // ---- Mouse ----

    fn handle_at(&self, p: Pt, tolerance: f32) -> Option<(usize, usize)> {
        let index = self.selected?;
        let handles = self.doc.items().get(index)?.handles();
        let near = |h: &Pt| (h.x - p.x).hypot(h.y - p.y) <= tolerance * 1.5;
        Some((index, handles.iter().position(near)?))
    }

    /// Lets the mouse draw and change annotations. `to_image` finds the place in
    /// the picture, which is shown `zoom` times as large.
    pub fn pointer(&mut self, ui: &egui::Ui, response: &egui::Response, to_image: &dyn Fn(Pos2) -> Pt, zoom: f32) {
        let tolerance = TOLERANCE / zoom;
        let Some(pointer) = response.interact_pointer_pos().or(response.hover_pos()) else { return };
        let here = to_image(pointer);
        if response.drag_started_by(PointerButton::Primary) {
            // Drags are recognised late; what counts is where the button went down.
            let origin = ui.input(|i| i.pointer.press_origin()).map_or(here, to_image);
            self.start_drag(origin, here, tolerance);
        }
        // The last movement may arrive together with the release.
        if response.dragged() || response.drag_stopped() {
            self.continue_drag(ui, here, to_image, tolerance);
        }
        if response.drag_stopped() {
            if let Some(Drag::Draw(index)) = self.drag.take() {
                if self.doc.items().get(index).is_some_and(Item::is_degenerate) {
                    self.doc.abandon();
                } else {
                    self.selected = Some(index);
                }
                self.revision += 1;
            }
        }
        if response.clicked() {
            self.click(here, tolerance);
        }
        if response.double_clicked() {
            self.edit_text(here, tolerance);
        }
        ui.ctx().set_cursor_icon(match self.tool {
            _ if self.handle_at(here, tolerance).is_some() => CursorIcon::Grab,
            Tool::Select if self.doc.hit(here, tolerance).is_some() => CursorIcon::Move,
            Tool::Select => CursorIcon::Default,
            Tool::Draw(Kind::Text) => CursorIcon::Text,
            _ => CursorIcon::Crosshair,
        });
    }

    fn start_drag(&mut self, origin: Pt, here: Pt, tolerance: f32) {
        self.finish_typing();
        self.drag = if let Some((index, handle)) = self.handle_at(origin, tolerance) {
            self.doc.checkpoint();
            Some(Drag::Handle { index, handle })
        } else {
            match self.tool {
                Tool::Select => self.doc.hit(origin, tolerance).map(|index| {
                    self.selected = Some(index);
                    self.doc.checkpoint();
                    Drag::Move { index, last: origin }
                }),
                Tool::Draw(kind) if !kind.is_placed() => {
                    let points = if let Kind::Stamp(_) = kind { vec![origin] } else { vec![origin, here] };
                    let index = self.doc.add(Item::new(kind, points, self.style.clone()));
                    self.selected = None;
                    Some(Drag::Draw(index))
                }
                _ => None,
            }
        };
        self.revision += 1;
    }

    fn continue_drag(&mut self, ui: &egui::Ui, here: Pt, to_image: &dyn Fn(Pos2) -> Pt, tolerance: f32) {
        let Some(drag) = &mut self.drag else { return };
        let (Drag::Draw(index) | Drag::Move { index, .. } | Drag::Handle { index, .. }) = *drag;
        let Some(item) = self.doc.item_mut(index) else { return };
        match drag {
            Drag::Draw(_) if item.kind == Kind::Pen => {
                // Every movement counts, or strokes turn angular when frames
                // are slow.
                ui.input(|i| {
                    let press = |e: &egui::Event| matches!(e, egui::Event::PointerButton { pressed: true, .. });
                    let start = i.events.iter().rposition(press).map_or(0, |at| at + 1);
                    for event in &i.events[start..] {
                        if let egui::Event::PointerMoved(p) = event {
                            item.points.push(to_image(*p));
                        }
                    }
                });
            }
            Drag::Draw(_) if matches!(item.kind, Kind::Stamp(_)) => {
                // A slight movement while clicking is not a size.
                let from = item.points[0];
                if (here.x - from.x).hypot(here.y - from.y) > tolerance * 2.0 {
                    item.drag_handle(0, here);
                }
            }
            Drag::Draw(_) => {
                let square = ui.input(|i| i.modifiers.shift);
                item.points[1] = if square { constrain(item.kind, item.points[0], here) } else { here };
            }
            Drag::Move { last, .. } => {
                item.translate(here.x - last.x, here.y - last.y);
                *last = here;
            }
            Drag::Handle { handle, .. } => item.drag_handle(*handle, here),
        }
        self.revision += 1;
    }

    fn click(&mut self, here: Pt, tolerance: f32) {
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
                    item.number = self.doc.next_step(self.style.numbering);
                }
                if kind == Kind::Label {
                    item.text = self.label.to_owned();
                }
                let index = self.doc.add(item);
                self.selected = Some(index);
                self.typing = (kind == Kind::Text).then_some(index);
                self.revision += 1;
            }
            _ => self.selected = hit,
        }
    }

    fn edit_text(&mut self, here: Pt, tolerance: f32) {
        let items = self.doc.items();
        let hit = self.doc.hit(here, tolerance).filter(|i| items[*i].kind.has_text());
        let hit = hit.or_else(|| items.iter().rposition(|item| item.encloses(here)));
        if let Some(index) = hit.filter(|_| self.typing.is_none()) {
            self.doc.checkpoint();
            self.selected = Some(index);
            self.typing = Some(index);
        }
    }

    // ---- On top of the picture ----

    /// Marks the selected item.
    pub fn paint(&self, painter: &egui::Painter, to_ui: impl Fn(Pt) -> Pos2) {
        let Some(item) = self.selected.and_then(|i| self.doc.items().get(i)) else { return };
        let b = item.bounds();
        let outline = egui::Rect::from_min_max(to_ui(b.min), to_ui(b.max)).expand(3.0);
        painter.rect_stroke(outline, 0.0, Stroke::new(1.0, ACCENT), StrokeKind::Outside);
        for handle in item.handles() {
            painter.circle(to_ui(handle), 5.0, Color32::WHITE, Stroke::new(1.5, ACCENT));
        }
    }

    /// Entry field below the text being typed; the picture shows the result live.
    pub fn text_box(&mut self, ui: &mut egui::Ui, to_ui: impl Fn(Pt) -> Pos2, zoom: f32) {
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
            self.revision += 1;
        }
    }
}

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

/// A picture that was just pasted.
pub fn pasted(ui: &egui::Ui) -> Option<RgbaImage> {
    let image = ui.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::PasteImage(image) => Some(image.clone()),
            _ => None,
        })
    })?;
    let bytes = image.pixels().iter().flat_map(|color| color.to_srgba_unmultiplied()).collect();
    let [w, h] = image.resolution();
    RgbaImage::from_raw(w as u32, h as u32, bytes)
}

/// A button for a symbol: where to draw that, and in which colour.
pub fn icon_button(ui: &mut egui::Ui, selected: bool, enabled: bool) -> (egui::Rect, egui::Response, Color32) {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), sense);
    let visuals = ui.style().interact_selectable(&response, selected);
    if selected || (enabled && response.hovered()) {
        ui.painter().rect_filled(rect, 6.0, if selected { ACCENT } else { visuals.weak_bg_fill });
    }
    let color = match (enabled, selected) {
        (false, _) => ui.visuals().text_color().gamma_multiply(0.3),
        (true, true) => ON_ACCENT,
        (true, false) => visuals.fg_stroke.color,
    };
    (rect.shrink(7.0), response, color)
}

/// An arrow that turns back, or forward again.
fn draw_undo(painter: &egui::Painter, r: egui::Rect, redo: bool, color: Color32) {
    let line = Stroke::new(1.6, color);
    let at = |x: f32, y: f32| r.min + vec2(if redo { 1.0 - x } else { x }, y) * r.size();
    let turn = |i: i32| {
        let angle = std::f32::consts::PI * (i as f32 / 8.0 - 0.5);
        at(0.62 + 0.33 * angle.cos(), 0.6 + 0.3 * angle.sin())
    };
    let mut points = vec![at(0.05, 0.3), at(0.62, 0.3)];
    points.extend((0..=8).map(turn));
    points.push(at(0.25, 0.9));
    painter.line(points, line);
    painter.line(vec![at(0.32, 0.02), at(0.05, 0.3), at(0.32, 0.58)], line);
}

/// Tool symbols are drawn, not taken from a font that may lack them.
pub fn draw_tool(painter: &egui::Painter, r: egui::Rect, tool: Tool, color: Color32) {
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
        Tool::CutOut => {
            // Two parts of a page, moving together.
            path(&[(0.05, 0.28), (0.05, 0.0), (0.95, 0.0), (0.95, 0.28)]);
            path(&[(0.05, 0.72), (0.05, 1.0), (0.95, 1.0), (0.95, 0.72)]);
            for x in [0.0, 0.4, 0.8] {
                path(&[(x, 0.5), (x + 0.2, 0.5)]);
            }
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
            Kind::Erase => {
                // A slanted block, half of it dipped in.
                let corners = [(0.45, 0.05), (0.95, 0.4), (0.55, 0.9), (0.05, 0.55)];
                path(&[corners[0], corners[1], corners[2], corners[3], corners[0]]);
                let half = [(0.25, 0.3), (0.75, 0.65), (0.55, 0.9), (0.05, 0.55)];
                let half = half.map(|p| at(p.0, p.1)).to_vec();
                painter.add(egui::Shape::convex_polygon(half, color, Stroke::NONE));
                path(&[(0.5, 1.0), (1.0, 1.0)]);
            }
            Kind::Magnify => {
                painter.circle_stroke(at(0.42, 0.42), r.height() * 0.4, line);
                path(&[(0.72, 0.72), (1.0, 1.0)]);
                path(&[(0.22, 0.42), (0.62, 0.42)]);
                path(&[(0.42, 0.22), (0.42, 0.62)]);
            }
            Kind::Image => {
                painter.rect_stroke(r.shrink2(vec2(-0.5, 1.5)), 1.5, line, StrokeKind::Middle);
                path(&[(0.05, 0.8), (0.35, 0.45), (0.6, 0.75), (0.75, 0.6), (0.95, 0.8)]);
                painter.circle_filled(at(0.72, 0.33), 1.6, color);
            }
            Kind::Spotlight => {
                painter.rect_filled(r, 1.0, color.gamma_multiply(0.35));
                painter.rect_filled(r.shrink2(vec2(3.0, 4.5)), 0.0, color);
            }
        },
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
