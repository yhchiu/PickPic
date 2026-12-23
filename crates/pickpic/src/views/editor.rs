//! The annotation editor.

use super::annotator::{Annotator, Tool};
use super::FULL;
use crate::app::Command;
use crate::gui::{Cx, View, ACCENT, ON_ACCENT};
use crate::tasks::Meta;
use egui::{pos2, vec2, Color32, CursorIcon, Event, Key, Modifiers, PointerButton, Pos2, Sense, Stroke, StrokeKind};
use pickpic_core::annotate::{pt, Document, Kind, Pt};
use pickpic_core::config::AfterCapture;
use pickpic_core::i18n::t;
use pickpic_core::{Rect, RgbaImage};
use std::sync::Arc;

const PICTURE: u64 = 1;

pub struct Editor {
    notes: Annotator,
    meta: Meta,
    crop: Option<Rect>,
    /// Where dragging the area began, in the picture.
    crop_from: Pt,
    /// Points per image pixel; `None` fits the window.
    zoom: Option<f32>,
    pan: egui::Vec2,
    panning: bool,
    /// Revision of the picture on display.
    shown: Option<u64>,
}

impl Editor {
    pub fn new(image: RgbaImage, meta: Meta) -> Self {
        Self {
            notes: Annotator::new(Document::new(image), Tool::Draw(Kind::Rect)),
            meta,
            crop: None,
            crop_from: Pt::default(),
            zoom: None,
            pan: egui::Vec2::ZERO,
            panning: false,
            shown: None,
        }
    }

    fn apply_crop(&mut self) {
        if let Some(area) = self.crop.take() {
            self.notes.reshape(|doc| doc.crop(area));
        }
    }

    /// Runs the given tasks on the edited image.
    fn finish(&mut self, cx: &mut Cx, tasks: AfterCapture) {
        let image = Arc::new(self.notes.export());
        cx.shared.send(Command::Finish(image, self.meta.clone(), tasks));
    }

    fn save(&mut self, cx: &mut Cx) {
        self.finish(cx, AfterCapture { save_file: true, notify: true, ..AfterCapture::NOTHING });
    }

    fn copy(&mut self, cx: &mut Cx) {
        self.finish(cx, AfterCapture { copy_image: true, notify: true, ..AfterCapture::NOTHING });
    }

    fn shortcuts(&mut self, ui: &egui::Ui, cx: &mut Cx) {
        if self.notes.shortcuts(ui) {
            return;
        }
        if ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
            self.copy(cx);
        }
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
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
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            self.notes.toolbar(ui, cx);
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
                cx.shared.send(Command::SaveAs(image, self.meta.clone()));
            }
            if ui.button(t("Upload", "上傳")).clicked() {
                self.finish(cx, AfterCapture { upload: true, notify: true, ..AfterCapture::NOTHING });
            }
            if ui.button(t("Pin", "釘選")).clicked() {
                self.finish(cx, AfterCapture { pin: true, ..AfterCapture::NOTHING });
            }
            let done = egui::Button::new(egui::RichText::new(t("Done", "完成")).color(ON_ACCENT).strong());
            let hint = t("Run the usual after-capture tasks and close", "執行平常的擷取後動作並關閉");
            if ui.add(done.fill(ACCENT)).on_hover_text(hint).clicked() {
                let settings = cx.shared.settings.with(self.meta.workflow.as_deref());
                let tasks = AfterCapture { open_editor: false, ..settings.after_capture };
                self.finish(cx, tasks);
                cx.close = true;
            }
        });
        if self.notes.tool() != Tool::Crop {
            self.crop = None;
        }
    }

    fn style_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            if self.notes.tool() == Tool::Crop {
                ui.label(t("Drag the area to keep.", "拖曳選取要保留的範圍。"));
                if self.crop.is_some() && ui.button(t("Apply crop (Enter)", "套用裁切 (Enter)")).clicked() {
                    self.apply_crop();
                }
            } else {
                self.notes.style_controls(ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (w, h) = self.notes.size();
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

    fn canvas(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = self.notes.size();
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
        if response.drag_started_by(PointerButton::Middle) {
            self.zoom = Some(zoom);
            self.panning = true;
        }
        if self.panning {
            self.pan += response.drag_delta();
            self.panning = !response.drag_stopped();
        }
        // Whole physical pixels keep a picture at 100% exact.
        let origin = area.center() + self.pan - size * zoom / 2.0;
        let origin = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);
        let to_image = |p: Pos2| pt((p.x - origin.x) / zoom, (p.y - origin.y) / zoom);
        let to_ui = |p: Pt| pos2(origin.x + p.x * zoom, origin.y + p.y * zoom);

        if self.notes.tool() == Tool::Crop {
            self.choose_area(ui, &response, to_image);
        } else {
            self.notes.pointer(ui, &response, &to_image, zoom);
        }

        if self.shown != Some(self.notes.revision()) {
            cx.pictures.set(PICTURE, Arc::new(self.notes.render()));
            self.shown = Some(self.notes.revision());
        }
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
        // The size may just have changed through a crop.
        let (w, h) = self.notes.size();
        let picture = egui::Rect::from_min_size(origin, vec2(w as f32, h as f32) * zoom);
        painter.image(egui::TextureId::User(PICTURE), picture, FULL, Color32::WHITE);

        self.notes.paint(&painter, to_ui);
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
        self.notes.text_box(ui, to_ui, zoom);
    }

    /// Dragging the part of the picture to keep.
    fn choose_area(&mut self, ui: &egui::Ui, response: &egui::Response, to_image: impl Fn(Pos2) -> Pt) {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        let button = PointerButton::Primary;
        let Some(here) = response.interact_pointer_pos().map(&to_image) else { return };
        if response.drag_started_by(button) {
            // Drags are recognised late; what counts is where the button went down.
            self.crop_from = ui.input(|i| i.pointer.press_origin()).map_or(here, &to_image);
        }
        if response.dragged_by(button) || response.drag_stopped_by(button) {
            let (w, h) = self.notes.size();
            let px = |p: Pt| (p.x.floor() as i32, p.y.floor() as i32);
            self.crop = Rect::from_corners(px(self.crop_from), px(here)).intersect(&Rect::new(0, 0, w, h));
        }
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
