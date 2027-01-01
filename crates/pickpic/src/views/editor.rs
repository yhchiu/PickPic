//! The annotation editor.

use super::annotator::{draw_tool, icon_button, Annotator, Tool};
use super::live::Live;
use super::main::Page;
use super::{effects, options, squares, FULL, PICTURE_FILES};
use crate::app::Command;
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use crate::tasks::{self, Meta};
use egui::{pos2, vec2, Color32, CursorIcon, Event, Key, Modifiers, PointerButton, Pos2, Sense, Stroke, StrokeKind};
use pickpic_core::annotate::{pt, Document, Kind, Pt};
use pickpic_core::config::{AfterCapture, Settings};
use pickpic_core::i18n::t;
use pickpic_core::preset::{Effect, Placement, Preset};
use pickpic_core::stamps::Stamp;
use pickpic_core::{Rect, RgbaImage};
use std::path::Path;
use std::sync::Arc;

const PICTURE: u64 = 1;
/// What is seen through a picture.
const SQUARES: u64 = 2;

pub struct Editor {
    notes: Annotator,
    meta: Meta,
    /// Name of the image effects that what leaves the editor gets; empty for none.
    effects: String,
    /// Those in use, if they were changed for this picture only.
    own: Option<Preset>,
    /// Whether the panel to change them is open.
    adjusting: bool,
    /// What to keep when cropping, or to remove when cutting out.
    area: Option<Rect>,
    /// Where dragging the area began, in the picture.
    area_from: Pt,
    /// The tool the area is for.
    area_tool: Tool,
    /// Points per pixel of what is shown; `None` fits the window.
    zoom: Option<f32>,
    pan: egui::Vec2,
    panning: bool,
    /// Place in the picture that is in the middle of the window.
    middle: Pt,
    live: Live,
    /// Whether to show the effects.
    preview: bool,
    /// Size of the picture with squares, in pixels.
    squares: (u32, u32),
}

/// How the picture lies in the window.
#[derive(Clone, Copy)]
struct Layout {
    /// The upper left corner of what is shown, and points per pixel of it.
    origin: Pos2,
    zoom: f32,
    placement: Placement,
}

impl Layout {
    fn to_image(self, p: Pos2) -> Pt {
        self.placement.back(pt((p.x - self.origin.x) / self.zoom, (p.y - self.origin.y) / self.zoom))
    }

    fn to_ui(self, p: Pt) -> Pos2 {
        let p = self.placement.forth(p);
        pos2(self.origin.x + p.x * self.zoom, self.origin.y + p.y * self.zoom)
    }

    /// Points per pixel of the picture without effects.
    fn scale(self) -> f32 {
        self.zoom * self.placement.scale()
    }

    fn shown(self) -> egui::Rect {
        let (w, h) = self.placement.size;
        egui::Rect::from_min_size(self.origin, vec2(w as f32, h as f32) * self.zoom)
    }
}

impl Editor {
    pub fn new(doc: Document, meta: Meta, effects: String) -> Self {
        let (w, h) = doc.size();
        let middle = pt(w as f32 / 2.0, h as f32 / 2.0);
        Self {
            middle,
            notes: Annotator::new(doc, Tool::Draw(Kind::Rect), true),
            meta,
            effects,
            own: None,
            adjusting: false,
            area: None,
            area_from: Pt::default(),
            area_tool: Tool::Select,
            zoom: None,
            pan: egui::Vec2::ZERO,
            panning: false,
            live: Live::new(PICTURE),
            preview: true,
            squares: (0, 0),
        }
    }

    /// Brings what is shown up to date.
    fn refresh(&mut self, cx: &mut Cx) {
        // Those tools are for the picture as it is.
        let plain = !self.preview || matches!(self.notes.tool(), Tool::Crop | Tool::CutOut);
        let settings = &cx.shared.settings;
        let preset = if plain { None } else { self.preset(settings).cloned() };
        let settings = preset.as_ref().map(|_| settings.with(self.meta.workflow.as_deref()));
        let context = |(w, h)| tasks::effects_context(&settings.unwrap_or_default(), &self.meta, w, h);
        self.live.refresh(&mut self.notes, preset.as_ref(), context, cx);
    }

    /// The effects in use, if any.
    fn preset<'a>(&'a self, settings: &'a Settings) -> Option<&'a Preset> {
        self.own.as_ref().or_else(|| settings.preset(&self.effects).ok().flatten())
    }

    /// The effects to change. They have to have some name, for messages.
    fn draft(&self, settings: &Settings) -> Preset {
        let new = || Preset { name: t("Image effects", "圖片效果").to_owned(), steps: Vec::new() };
        self.preset(settings).cloned().unwrap_or_else(new)
    }

    /// Those that were changed until they are the same again are not changed.
    fn adjust(&mut self, draft: Preset, settings: &Settings) {
        let saved = settings.preset(&self.effects).ok().flatten().map_or(&[][..], |preset| &preset.steps);
        self.own = (draft.steps != saved).then_some(draft);
    }

    pub fn set_watermark(&mut self, step: usize, file: &Path, settings: &Settings) {
        let mut draft = self.draft(settings);
        if let Some(Effect::Picture(mark)) = draft.steps.get_mut(step) {
            mark.path = file.display().to_string();
        }
        self.adjust(draft, settings);
    }

    fn meta(&self) -> Meta {
        Meta { effects: self.own.clone().map(Arc::new), ..self.meta.clone() }
    }

    fn layout(&self, area: egui::Rect, ppp: f32) -> Layout {
        let placement = self.live.placement();
        let size = vec2(placement.size.0 as f32, placement.size.1 as f32);
        let zoom = self.zoom.unwrap_or_else(|| super::fit(size / ppp, area.shrink(12.0)).width() / size.x);
        // Whole physical pixels keep a picture at 100% exact.
        let origin = area.center() + self.pan - size * zoom / 2.0;
        let origin = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);
        Layout { origin, zoom, placement }
    }

    fn apply_area(&mut self) {
        let Some(area) = self.area.take() else { return };
        match self.notes.tool() {
            Tool::Crop => self.notes.reshape(|doc| doc.crop(area)),
            Tool::CutOut => self.notes.reshape(|doc| doc.cut_out(area)),
            _ => {}
        }
    }

    /// Puts another picture into the middle of what is visible.
    pub fn insert(&mut self, picture: RgbaImage) {
        let (w, h) = self.notes.size();
        self.notes.insert(picture, self.middle, Rect::new(0, 0, w, h));
    }

    pub fn stamp_with(&mut self, stamp: Stamp) {
        self.notes.stamp_with(stamp);
    }

    /// Runs the given tasks on the edited image.
    fn finish(&mut self, cx: &mut Cx, tasks: AfterCapture) {
        let image = Arc::new(self.notes.export());
        let tasks = AfterCapture { effects: self.effects.clone(), ..tasks };
        let meta = Meta { open: !cx.close, ..self.meta() };
        cx.shared.send(Command::Finish(image, meta, tasks));
    }

    fn save(&mut self, cx: &mut Cx) {
        self.finish(cx, AfterCapture::save_only());
    }

    fn print(&mut self, cx: &mut Cx) {
        cx.shared.send(Command::Print(Arc::new(self.notes.export()), self.meta(), self.effects.clone()));
    }

    fn copy(&mut self, cx: &mut Cx) {
        self.finish(cx, AfterCapture::copy_only());
    }

    fn shortcuts(&mut self, ui: &egui::Ui, cx: &mut Cx) {
        if self.notes.shortcuts(ui) {
            return;
        }
        if ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
            self.copy(cx);
        }
        if let Some(picture) = super::annotator::pasted(ui) {
            self.insert(picture);
        }
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::NONE, Key::I) {
            choose_picture(cx);
        }
        if pressed(Modifiers::COMMAND, Key::S) {
            self.save(cx);
        }
        if pressed(Modifiers::COMMAND, Key::P) {
            self.print(cx);
        }
        if pressed(Modifiers::COMMAND, Key::Num0) {
            (self.zoom, self.pan) = (None, egui::Vec2::ZERO);
        }
        if pressed(Modifiers::NONE, Key::Enter) {
            self.apply_area();
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            self.area = None;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            self.notes.tool_buttons(ui, cx);
            let (rect, response, color) = icon_button(ui, false, true);
            draw_tool(ui.painter(), rect, Tool::Draw(Kind::Image), color);
            if response.on_hover_text(t("Insert a picture (I)", "插入圖片 (I)")).clicked() {
                choose_picture(cx);
            }
            ui.separator();
            self.notes.undo_buttons(ui);
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.separator();
            if ui.button(t("Copy", "複製")).clicked() {
                self.copy(cx);
            }
            if ui.button(t("Save", "儲存")).clicked() {
                self.save(cx);
            }
            if ui.button(t("Save as…", "另存新檔…")).clicked() {
                let image = Arc::new(self.notes.export());
                cx.shared.send(Command::SaveAs(image, self.meta(), self.effects.clone()));
            }
            if ui.button(t("Upload", "上傳")).clicked() {
                self.finish(cx, AfterCapture { upload: true, notify: true, ..AfterCapture::NOTHING });
            }
            if ui.button(t("Pin", "釘選")).clicked() {
                self.finish(cx, AfterCapture { pin: true, ..AfterCapture::NOTHING });
            }
            let (rect, response, color) = icon_button(ui, false, true);
            draw_printer(ui.painter(), rect, color);
            if response.on_hover_text(t("Print (Ctrl+P)", "列印 (Ctrl+P)")).clicked() {
                self.print(cx);
            }
            let done = egui::Button::new(egui::RichText::new(t("Done", "完成")).color(ON_ACCENT).strong());
            let hint = t("Run the usual after-capture tasks and close", "執行平常的擷取後動作並關閉");
            if ui.add(done.fill(ACCENT)).on_hover_text(hint).clicked() {
                let settings = cx.shared.settings.with(self.meta.workflow.as_deref());
                let tasks = AfterCapture { open_editor: false, ..settings.after_capture };
                cx.close = true;
                self.finish(cx, tasks);
            }
        });
        if self.notes.tool() != self.area_tool {
            (self.area, self.area_tool) = (None, self.notes.tool());
        }
    }

    fn style_bar(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            let (hint, apply) = match self.notes.tool() {
                Tool::Crop => {
                    (t("Drag the area to keep.", "拖曳選取要保留的範圍。"), t("Apply crop (Enter)", "套用裁切 (Enter)"))
                }
                Tool::CutOut => (
                    t(
                        "Drag across what to remove, down for rows or sideways for columns.",
                        "拖過要移除的部分：往下拖移除橫列，往旁邊拖移除直欄。",
                    ),
                    t("Cut out (Enter)", "剪掉 (Enter)"),
                ),
                _ => {
                    self.notes.style_controls(ui);
                    ("", "")
                }
            };
            if !hint.is_empty() {
                ui.label(hint);
                if self.area.is_some() && ui.button(apply).clicked() {
                    self.apply_area();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (w, h) = self.live.placement().size;
                ui.weak(format!("{w} × {h}"));
                let fit = ui.selectable_label(self.zoom.is_none(), t("Fit", "符合視窗"));
                if fit.on_hover_text("Ctrl+0").clicked() {
                    (self.zoom, self.pan) = (None, egui::Vec2::ZERO);
                }
                if ui.button("100%").clicked() {
                    (self.zoom, self.pan) = (Some(1.0 / ui.ctx().pixels_per_point()), egui::Vec2::ZERO);
                }
                self.effects_controls(ui, cx);
            });
        });
    }

    fn effects_controls(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        if !self.effects.is_empty() || self.own.is_some() {
            let (rect, response, color) = icon_button(ui, self.preview, true);
            draw_eye(ui.painter(), rect, color);
            if response.on_hover_text(t("Show the effects here", "在這裡顯示效果")).clicked() {
                self.preview = !self.preview;
            }
        }
        let hint = t(
            "Applied when you save, copy, upload or finish. Until then you can draw below them",
            "儲存、複製、上傳或完成時才真正套用，在那之前都可以繼續標註",
        );
        let edit = |ui: &mut egui::Ui| {
            ui.separator();
            if ui.button(t("Edit the effects…", "編輯圖片效果…")).clicked() {
                cx.shared.send(Command::ShowPage(Page::Effects));
                ui.close();
            }
        };
        let before = self.effects.clone();
        let (rect, response, color) = icon_button(ui, self.adjusting, true);
        draw_sliders(ui.painter(), rect, color);
        if response.on_hover_text(t("Adjust the effects for this picture", "為這張圖片調整效果")).clicked() {
            self.adjusting = !self.adjusting;
        }
        let presets = &cx.shared.settings.effects;
        options::effects(ui, &mut self.effects, self.own.is_some(), presets, edit).on_hover_text(hint);
        if self.effects != before {
            self.own = None;
        }
        if ui.available_width() > 70.0 {
            ui.weak(t("Effects", "圖片效果"));
        }
    }

    /// The same controls as on the page of effects, but for this picture.
    fn effects_panel(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let saved = cx.shared.settings.effects.iter().any(|preset| preset.name == self.effects);
        // Always there: if it appeared with the first digit, the field would lose the rest.
        egui::Panel::bottom("keep").frame(egui::Frame::NONE).show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| self.keep_effects(ui, cx, saved));
        });
        // Not before the buttons, which may change what it is.
        let settings = &cx.shared.settings;
        let mut draft = self.draft(settings);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let title = if saved { self.effects.as_str() } else { t("Image effects", "圖片效果") };
            ui.label(egui::RichText::new(title).strong());
            ui.weak(t("Changes are for this picture only.", "這裡的調整只影響這張圖片。"));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let (proxy, window) = (&cx.shared.proxy, cx.window.id());
                let answer = |step| move |file| Command::Watermark(window, step, file);
                effects::steps(ui, &mut draft, |step| effects::browse(proxy.clone(), answer(step)));
            });
        });
        self.adjust(draft, settings);
    }

    /// What to do with changed effects besides applying them.
    fn keep_effects(&mut self, ui: &mut egui::Ui, cx: &mut Cx, saved: bool) {
        let changed = self.own.is_some();
        let mut button = |able: bool, label: &str| ui.add_enabled(changed && able, egui::Button::new(label));
        let hint = t("Also for later captures", "以後的擷取也會用調整後的效果");
        let save = button(saved, t("Save to the set", "存回這一組")).on_hover_text(hint);
        let add = button(true, t("Save as a new set", "存成新的一組"));
        let undo = button(true, t("Undo the changes", "取消調整"));
        let Some(own) = &mut self.own else { return };
        if save.clicked() {
            let own = own.clone();
            cx.shared.send(Command::Change(Box::new(move |settings| {
                let place = settings.effects.iter_mut().find(|preset| preset.name == own.name);
                place.into_iter().for_each(|preset| preset.steps.clone_from(&own.steps));
            })));
            cx.shared.send(Command::EffectsChanged);
        }
        if add.clicked() {
            let base = if saved { own.name.as_str() } else { t("Effects", "效果") };
            let taken = |s: &Settings, name: &str| s.effects.iter().any(|preset| preset.name == name);
            own.name = cx.shared.settings.free_name(base, taken);
            self.effects.clone_from(&own.name);
            let own = own.clone();
            cx.shared.send(Command::Change(Box::new(move |settings| settings.effects.push(own))));
            cx.shared.send(Command::EffectsChanged);
        }
        if undo.clicked() {
            self.own = None;
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        self.refresh(cx);
        let fitted = self.layout(area, ppp).zoom;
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
        if response.drag_started_by(PointerButton::Middle) {
            self.zoom = Some(zoom);
            self.panning = true;
        }
        if self.panning {
            self.pan += response.drag_delta();
            self.panning = !response.drag_stopped();
        }
        let layout = self.layout(area, ppp);
        let middle = layout.to_image(area.center());
        let (w, h) = self.notes.size();
        self.middle = pt(middle.x.clamp(0.0, w as f32), middle.y.clamp(0.0, h as f32));

        if matches!(self.notes.tool(), Tool::Crop | Tool::CutOut) {
            self.choose_area(ui, &response, |p| layout.to_image(p));
        } else {
            self.notes.pointer(ui, &response, &|p| layout.to_image(p), layout.scale());
        }

        self.refresh(cx);
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
        // Its size may just have changed.
        let layout = self.layout(area, ppp);
        let to_ui = |p: Pt| layout.to_ui(p);
        let picture = layout.shown();
        if self.live.is_transparent() {
            self.paint_squares(&painter, picture.intersect(area), area.size() * ppp, cx);
        }
        painter.image(egui::TextureId::User(PICTURE), picture, FULL, Color32::WHITE);
        self.explain(&painter, area, &cx.shared.settings.effects);

        self.notes.paint(&painter, to_ui);
        let area = self.area.map(|a| {
            let end = to_ui(pt(a.right() as f32, a.bottom() as f32));
            egui::Rect::from_min_max(to_ui(pt(a.x as f32, a.y as f32)), end)
        });
        if let (Some(strip), Tool::CutOut) = (area, self.notes.tool()) {
            painter.rect_filled(strip, 0.0, DANGER.gamma_multiply(0.45));
            painter.rect_stroke(strip, 0.0, Stroke::new(1.5, DANGER), StrokeKind::Inside);
        } else if let Some(keep) = area {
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
        self.notes.text_box(ui, to_ui, layout.scale());
    }

    /// For what can be seen through the picture, of which `visible` is the part in the
    /// window. `room` is what they may have to fill, in pixels.
    fn paint_squares(&mut self, painter: &egui::Painter, visible: egui::Rect, room: egui::Vec2, cx: &mut Cx) {
        let wanted = (room.x.ceil().max(1.0) as u32, room.y.ceil().max(1.0) as u32);
        if self.squares != wanted {
            let mut picture = RgbaImage::new(wanted.0, wanted.1);
            squares(&mut picture);
            cx.pictures.set(SQUARES, Arc::new(picture));
            self.squares = wanted;
        }
        let ppp = painter.pixels_per_point();
        let end = visible.size() * ppp / vec2(wanted.0 as f32, wanted.1 as f32);
        let part = egui::Rect::from_min_max(Pos2::ZERO, end.to_pos2());
        painter.image(egui::TextureId::User(SQUARES), visible, part, Color32::WHITE);
    }

    /// Says why effects cannot be shown.
    fn explain(&self, painter: &egui::Painter, area: egui::Rect, presets: &[Preset]) {
        let known = self.own.is_some() || presets.iter().any(|preset| preset.name == self.effects);
        let missing = !self.effects.is_empty() && !known;
        let gone = || format!("{}: {}", t("These image effects do not exist", "找不到這組圖片效果"), self.effects);
        let Some(reason) = missing.then(gone).or(self.live.failure().map(ToOwned::to_owned)) else { return };
        let width = area.width() - 48.0;
        let words = painter.layout(reason, egui::FontId::proportional(14.0), Color32::WHITE, width);
        let place = egui::Rect::from_min_size(area.min + vec2(12.0, 10.0), words.size() + vec2(24.0, 12.0));
        painter.rect_filled(place, 6.0, DANGER.gamma_multiply(0.85));
        painter.galley(place.min + vec2(12.0, 6.0), words, Color32::WHITE);
    }

    /// Dragging the part of the picture to keep or remove.
    fn choose_area(&mut self, ui: &egui::Ui, response: &egui::Response, to_image: impl Fn(Pos2) -> Pt) {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        let button = PointerButton::Primary;
        let Some(here) = response.interact_pointer_pos().map(&to_image) else { return };
        if response.drag_started_by(button) {
            // Drags are recognised late; what counts is where the button went down.
            self.area_from = ui.input(|i| i.pointer.press_origin()).map_or(here, &to_image);
        }
        if response.dragged_by(button) || response.drag_stopped_by(button) {
            let (w, h) = self.notes.size();
            let px = |p: Pt| (p.x.floor() as i32, p.y.floor() as i32);
            let mut area = Rect::from_corners(px(self.area_from), px(here));
            if self.notes.tool() == Tool::CutOut {
                area = if area.w > area.h { Rect::new(area.x, 0, area.w, h) } else { Rect::new(0, area.y, w, area.h) };
            }
            self.area = area.intersect(&Rect::new(0, 0, w, h));
        }
    }
}

fn draw_eye(painter: &egui::Painter, r: egui::Rect, color: Color32) {
    let line = Stroke::new(1.6, color);
    let lid = |up: f32| {
        let point = |i: i32| {
            let x = i as f32 / 8.0;
            r.min + vec2(x, 0.5 - up * (x * std::f32::consts::PI).sin()) * r.size()
        };
        painter.line((0..=8).map(point).collect::<Vec<_>>(), line);
    };
    lid(0.36);
    lid(-0.36);
    painter.circle_filled(r.center(), r.width() * 0.17, color);
}

fn draw_printer(painter: &egui::Painter, r: egui::Rect, color: Color32) {
    let at = |x: f32, y: f32| r.min + vec2(x, y) * r.size();
    let stroke = Stroke::new(1.6, color);
    painter.line(vec![at(0.24, 0.3), at(0.24, 0.02), at(0.76, 0.02), at(0.76, 0.3)], stroke);
    painter.line(vec![at(0.2, 0.76), at(0.0, 0.76), at(0.0, 0.3), at(1.0, 0.3), at(1.0, 0.76), at(0.8, 0.76)], stroke);
    painter.rect_stroke(egui::Rect::from_min_max(at(0.24, 0.6), at(0.76, 1.0)), 0.0, stroke, StrokeKind::Middle);
}

fn draw_sliders(painter: &egui::Painter, r: egui::Rect, color: Color32) {
    for (y, knob) in [(0.15, 0.7), (0.5, 0.3), (0.85, 0.6)] {
        let at = |x: f32| r.min + vec2(x, y) * r.size();
        painter.line_segment([at(0.0), at(1.0)], Stroke::new(1.6, color));
        painter.circle_filled(at(knob), r.width() * 0.16, color);
    }
}

/// Asks for a picture to insert, without waiting for the answer.
fn choose_picture(cx: &Cx) {
    let (proxy, window) = (cx.shared.proxy.clone(), cx.window.id());
    std::thread::spawn(move || {
        let name = t("Pictures", "圖片");
        let dialog = rfd::FileDialog::new().add_filter(name, &PICTURE_FILES);
        if let Some(path) = dialog.pick_file() {
            let _ = proxy.send_event(Command::Insert(window, path));
        }
    });
}

impl View for Editor {
    fn title(&self) -> Option<String> {
        Some(format!("PickPic — {}", t("Editor", "編輯器")))
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        self.shortcuts(ui, cx);
        egui::Panel::top("tools").show(ui, |ui| {
            ui.add_space(6.0);
            self.toolbar(ui, cx);
            self.style_bar(ui, cx);
            ui.add_space(4.0);
        });
        if self.adjusting {
            let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(12));
            let panel = egui::Panel::right("effects").exact_size(360.0).resizable(false).frame(frame);
            panel.show(ui, |ui| self.effects_panel(ui, cx));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.canvas(ui, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pickpic_core::preset::Scale;

    fn half() -> Effect {
        Effect::Scale(Scale { percent: 50 })
    }

    #[test]
    fn changed_effects_belong_to_one_picture() {
        let set = Preset { name: "Web".into(), steps: vec![half()] };
        let settings = Settings { effects: vec![set.clone()], ..Settings::default() };
        let document = || Document::new(RgbaImage::new(8, 8));
        let mut editor = Editor::new(document(), Meta::default(), "Web".into());
        assert_eq!(editor.preset(&settings), Some(&set));
        let mut draft = editor.draft(&settings);
        draft.steps.push(half());
        editor.adjust(draft.clone(), &settings);
        assert_eq!(editor.preset(&settings), Some(&draft));
        assert_eq!(editor.meta().effects.as_deref(), Some(&draft));
        // Back to what they were, or saved that way.
        editor.adjust(set.clone(), &settings);
        assert!(editor.own.is_none() && editor.meta().effects.is_none());
        editor.adjust(draft.clone(), &settings);
        let later = Settings { effects: vec![draft.clone()], ..Settings::default() };
        editor.adjust(editor.draft(&later), &later);
        assert!(editor.own.is_none());

        // Without a set there may still be effects.
        let mut editor = Editor::new(document(), Meta::default(), String::new());
        assert!(editor.preset(&settings).is_none() && editor.draft(&settings).steps.is_empty());
        editor.adjust(draft, &settings);
        assert_eq!(editor.preset(&settings).map(|preset| preset.steps.len()), Some(2));

        // The file dialog answers later, when that step may be something else.
        let mark = Effect::all().into_iter().find(|step| matches!(step, Effect::Picture(_))).unwrap();
        editor.adjust(Preset { name: "Marks".into(), steps: vec![half(), mark] }, &settings);
        editor.set_watermark(0, Path::new("a.png"), &settings);
        editor.set_watermark(1, Path::new("b.png"), &settings);
        editor.set_watermark(7, Path::new("c.png"), &settings);
        let steps = &editor.preset(&settings).unwrap().steps;
        assert!(steps[0] == half() && matches!(&steps[1], Effect::Picture(mark) if mark.path == "b.png"));
    }
}
