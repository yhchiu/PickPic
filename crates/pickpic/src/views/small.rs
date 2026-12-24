//! Small helper windows: notifications, pinned images and recording controls.

use super::{fit, FULL};
use crate::app::Command;
use crate::gui::{Cx, View, ACCENT, DANGER};
use crate::recorder::Control;
use egui::{pos2, vec2, Color32, PointerButton, Sense, Stroke, StrokeKind};
use pickpic_core::i18n::t;
use pickpic_core::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::dpi::PhysicalSize;

const PICTURE: u64 = 1;

/// Shown in the corner after a capture.
pub struct Toast {
    pub title: String,
    pub detail: String,
    pub error: bool,
    pub image: Option<Arc<RgbaImage>>,
    /// Opened by a click.
    pub target: Option<PathBuf>,
    pub until: Instant,
}

impl Toast {
    pub const SIZE: (f64, f64) = (340.0, 92.0);

    pub fn new(title: impl Into<String>, detail: impl Into<String>) -> Self {
        let until = Instant::now() + Duration::from_secs(5);
        Self { title: title.into(), detail: detail.into(), error: false, image: None, target: None, until }
    }

    pub fn error(detail: impl Into<String>) -> Self {
        let until = Instant::now() + Duration::from_secs(9);
        Self { error: true, until, ..Self::new(t("Something went wrong", "發生錯誤"), detail) }
    }
}

impl View for Toast {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let area = ui.ctx().content_rect();
        let response = ui.interact(area, ui.scope_id().with("toast"), Sense::click());
        if response.hovered() {
            self.until = self.until.max(Instant::now() + Duration::from_secs(2));
        }
        let left = self.until.saturating_duration_since(Instant::now());
        ui.ctx().request_repaint_after(left);
        cx.close = left.is_zero() || response.clicked() || response.secondary_clicked();
        if let (true, Some(target)) = (response.clicked(), &self.target) {
            crate::tasks::open_external(target);
        }

        let painter = ui.painter();
        let accent = if self.error { DANGER } else { ACCENT };
        painter.rect_filled(area, 0.0, ui.visuals().window_fill);
        painter.rect_stroke(area, 0.0, ui.visuals().window_stroke, StrokeKind::Inside);
        painter.rect_filled(area.with_max_x(area.left() + 4.0), 0.0, accent);
        let mut text = area.shrink2(vec2(18.0, 12.0));
        if let Some(image) = &self.image {
            let frame = area.with_min_x(area.right() - 116.0).shrink(10.0);
            let size = vec2(image.width() as f32, image.height() as f32);
            let id = cx.pictures.set(PICTURE, image.clone());
            painter.image(id, fit(size, frame), FULL, Color32::WHITE);
            text.max.x = frame.left() - 8.0;
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(egui::Label::new(egui::RichText::new(&self.title).strong()).truncate().selectable(false));
            let detail = egui::RichText::new(&self.detail).small();
            ui.add(egui::Label::new(detail).wrap().selectable(false));
        });
    }
}

/// An image that floats above other windows.
pub struct Pin {
    image: Arc<RgbaImage>,
    zoom: f32,
}

impl Pin {
    pub fn new(image: Arc<RgbaImage>) -> Self {
        Self { image, zoom: 1.0 }
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        let scaled = |v: u32| ((v as f32 * self.zoom).round() as u32).max(24);
        PhysicalSize::new(scaled(self.image.width()), scaled(self.image.height()))
    }
}

impl View for Pin {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let area = ui.ctx().content_rect();
        if !cx.pictures.has(PICTURE) {
            cx.pictures.set(PICTURE, self.image.clone());
        }
        ui.painter().image(egui::TextureId::User(PICTURE), area, FULL, Color32::WHITE);
        ui.painter().rect_stroke(area, 0.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
        let response = ui.interact(area, ui.scope_id().with("pin"), Sense::click_and_drag());
        if response.drag_started_by(PointerButton::Primary) {
            let _ = cx.window.drag_window();
        }
        let wheel = ui.input(|i| i.smooth_scroll_delta().y);
        if response.hovered() && wheel != 0.0 {
            self.zoom = (self.zoom * (wheel / 400.0).exp()).clamp(0.1, 8.0);
            let _ = cx.window.request_inner_size(self.size());
        }
        response.context_menu(|ui| {
            if ui.button(t("Copy", "複製")).clicked() {
                cx.shared.clipboard.set_image(self.image.clone());
                ui.close();
            }
            if ui.button(t("Edit", "編輯")).clicked() {
                cx.shared.send(Command::Edit(self.image.clone(), Default::default()));
                cx.close = true;
            }
            if ui.button(t("Original size", "原始大小")).clicked() {
                self.zoom = 1.0;
                let _ = cx.window.request_inner_size(self.size());
                ui.close();
            }
            if ui.button(t("Close", "關閉")).clicked() {
                cx.close = true;
            }
        });
        cx.close |= response.double_clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
    }
}

/// Where the user can put controls that the program cannot place itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Room {
    /// They are not recorded in any case.
    Anywhere,
    /// Next to what is recorded.
    Beside,
    /// Everything is recorded, so they have to go away.
    Nowhere,
}

/// Controls shown while a recording or scrolling capture runs.
pub struct Bar {
    control: Control,
    /// Seconds after which a recording ends; 0 if it does not.
    limit: u32,
    /// Unless they are where they belong.
    room: Option<Room>,
}

fn minutes(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl Bar {
    pub const SIZE: (f64, f64) = (380.0, 44.0);

    pub fn new(control: Control, limit: u32) -> Self {
        Self { control, limit, room: None }
    }

    pub fn movable(self, room: Room) -> Self {
        Self { room: Some(room), ..self }
    }
}

impl View for Bar {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let area = ui.ctx().content_rect();
        ui.painter().rect_filled(area, 0.0, ui.visuals().window_fill);
        let waiting = self.control.waiting();
        if self.room.is_some() {
            // The text would be selected instead.
            ui.style_mut().interaction.selectable_labels = false;
            // Not from the first moment on: the desktop would take over, and the buttons
            // would never be clicked.
            let response = ui.interact(area, ui.scope_id().with("bar"), Sense::click_and_drag());
            if response.drag_started_by(PointerButton::Primary) {
                let _ = cx.window.drag_window();
            }
        }
        if !waiting && self.control.running() && self.room == Some(Room::Nowhere) {
            self.room = Some(Room::Anywhere);
            cx.window.set_minimized(true);
        }
        ui.painter().rect_stroke(area, 0.0, ui.visuals().window_stroke, StrokeKind::Inside);
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(12.0, 8.0))), |ui| {
            ui.horizontal_centered(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                let recording = self.control.records();
                let running = self.control.running();
                let paused = running && self.control.paused();
                let color = if recording { DANGER } else { ACCENT };
                if recording && paused {
                    for x in [-3.0, 3.0] {
                        let bar = egui::Rect::from_center_size(dot.center() + vec2(x, 0.0), vec2(3.0, 11.0));
                        ui.painter().rect_filled(bar, 1.0, color);
                    }
                } else {
                    ui.painter().circle_filled(dot.center(), 5.0, color);
                }
                if !running {
                    // Finishing a video can take a while; the timer standing still
                    // without a word would look like a hang.
                    ui.label(t("Saving…", "正在儲存…"));
                } else if waiting {
                    ui.label(match self.room {
                        Some(Room::Nowhere) => t("Hides once you start", "開始後會自動縮小"),
                        _ => t("Drag this out of the picture", "請先拖到錄影範圍外"),
                    });
                } else if self.control.countdown() > 0 {
                    ui.label(format!("{} {}", t("Starts in", "即將開始："), self.control.countdown()));
                } else if self.control.preparing() {
                    ui.label(t("Getting ready…", "準備中…"));
                } else if recording {
                    let seconds = self.control.elapsed().as_secs();
                    ui.monospace(minutes(seconds));
                    if self.limit > 0 {
                        ui.weak(format!("/ {}", minutes(self.limit as u64)));
                    }
                    let levels: Vec<f32> = self.control.levels().into_iter().flatten().collect();
                    if !levels.is_empty() {
                        let (place, _) = ui.allocate_exact_size(vec2(36.0, 12.0), Sense::hover());
                        let first = place.center().y - 4.0 * (levels.len() - 1) as f32;
                        for (i, level) in levels.into_iter().enumerate() {
                            let center = pos2(place.center().x, first + 8.0 * i as f32);
                            let bar = egui::Rect::from_center_size(center, vec2(place.width(), 4.0));
                            ui.painter().rect_filled(bar, 1.0, ui.visuals().widgets.inactive.bg_fill);
                            let right = egui::lerp(bar.left()..=bar.right(), level);
                            ui.painter().rect_filled(bar.with_max_x(right), 1.0, ACCENT);
                        }
                    }
                    if paused {
                        ui.label(t("Paused", "已暫停"));
                    }
                } else if paused {
                    ui.label(t("Paused · move back to go on", "已暫停，滑鼠移回即繼續"));
                } else {
                    ui.label(format!("{} {} px", t("Scrolling ·", "捲動擷取中 ·"), self.control.rows()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Discard", "捨棄")).clicked() {
                        self.control.discard();
                    }
                    let finish = if recording { t("Stop", "停止") } else { t("Finish", "完成") };
                    if waiting {
                        if ui.button(t("Start", "開始")).clicked() {
                            self.control.go();
                        }
                    } else if running && ui.button(finish).clicked() {
                        self.control.stop();
                    }
                    let pause = if paused { t("Resume", "繼續") } else { t("Pause", "暫停") };
                    if recording && running && !self.control.preparing() && ui.button(pause).clicked() {
                        self.control.toggle_pause();
                    }
                });
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// One side of the frame around a region being recorded.
pub struct Edge;

impl View for Edge {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut Cx) {
        ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, DANGER);
    }
}
