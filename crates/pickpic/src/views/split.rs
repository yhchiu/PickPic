//! Cuts a picture into several: where it is cut, and what that looks like.

use super::{fit, squares, Small, FULL, PICTURE_FILES};
use crate::app::{Command, Proxy};
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use crate::tasks;
use egui::{pos2, vec2, Color32, RichText, Sense, Stroke};
use pickpic_core::i18n::t;
use pickpic_core::split::Split;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const PICTURE: u64 = 0;
/// The picture is shown with up to so many pixels in each direction.
const PREVIEW: f32 = 1200.0;

type Loaded = Arc<OnceLock<Result<Small, String>>>;

/// Shared with the thread that saves the pieces.
#[derive(Default)]
struct Work {
    done: AtomicUsize,
    stop: AtomicBool,
}

/// Where the pieces are, and how many.
pub type Pieces = (PathBuf, usize);

pub struct SplitWindow {
    file: PathBuf,
    /// Nothing until loading has begun.
    picture: Option<Loaded>,
    options: Split,
    work: Option<Arc<Work>>,
    result: Option<Result<Pieces, String>>,
}

impl SplitWindow {
    pub fn new(file: PathBuf, options: Split) -> Self {
        Self { file, picture: None, options, work: None, result: None }
    }

    /// Another picture in place of this one.
    pub fn show(&mut self, file: PathBuf) {
        self.stop();
        *self = Self::new(file, self.options.clone());
    }

    /// Called once the pieces are saved, or not.
    pub fn done(&mut self, file: &PathBuf, result: Result<Pieces, String>) {
        if *file == self.file {
            (self.work, self.result) = (None, Some(result));
        }
    }

    fn stop(&self) {
        if let Some(work) = &self.work {
            work.stop.store(true, Ordering::Relaxed);
        }
    }

    fn load(&mut self, cx: &mut Cx) {
        let (picture, file) = (Loaded::default(), self.file.clone());
        self.picture = Some(picture.clone());
        cx.pictures.remove(PICTURE);
        let (proxy, window) = (cx.shared.proxy.clone(), cx.window.id());
        std::thread::spawn(move || {
            let _ = picture.set(Small::load(&file, PREVIEW).map(|mut small| {
                squares(Arc::make_mut(&mut small.image));
                small
            }));
            let _ = proxy.send_event(Command::Redraw(window));
        });
    }

    fn loaded(&self) -> Option<Result<&Small, &String>> {
        self.picture.as_ref()?.get().map(Result::as_ref)
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        let options = &mut self.options;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut options.by_size, false, t("By number", "指定張數"));
            ui.selectable_value(&mut options.by_size, true, t("By size", "指定大小"));
            ui.separator();
            if options.by_size {
                for (label, side) in [(t("Width", "寬"), &mut options.width), (t("Height", "高"), &mut options.height)]
                {
                    ui.label(label);
                    ui.add(egui::DragValue::new(side).range(0..=1_000_000).suffix(" px"));
                }
                ui.weak(t("0 for the whole side", "0 表示不切這個方向"));
            } else {
                for (label, count) in [(t("Columns", "欄"), &mut options.columns), (t("Rows", "列"), &mut options.rows)]
                {
                    ui.label(label);
                    ui.add(egui::DragValue::new(count).range(1..=Split::MOST as u32).speed(0.05));
                }
            }
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        ui.horizontal(|ui| {
            if let Some(work) = &self.work {
                if ui.button(t("Cancel", "取消")).clicked() {
                    self.stop();
                }
                ui.spinner();
                ui.weak(work.done.load(Ordering::Relaxed).to_string());
                return ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            let pieces = match self.loaded() {
                None => return drop(ui.spinner()),
                Some(Err(reason)) => return drop(ui.colored_label(DANGER, reason)),
                Some(Ok(small)) => self.options.pieces(small.size),
            };
            let label = RichText::new(t("Split", "分割")).color(ON_ACCENT).strong();
            if ui.add_enabled(pieces.is_ok(), egui::Button::new(label).fill(ACCENT)).clicked() {
                self.start(cx);
            }
            match (&self.result, &pieces) {
                (Some(Ok((folder, count))), _) => {
                    ui.label(format!("{} {count} {}", t("Saved as", "已存成"), t("pictures", "張圖片")));
                    if ui.button(t("Show in folder", "開啟所在資料夾")).clicked() {
                        tasks::open_external(folder);
                    }
                }
                (Some(Err(reason)), _) => drop(ui.colored_label(DANGER, reason)),
                (None, Err(reason)) => drop(ui.weak(reason.to_string())),
                (None, Ok(pieces)) => {
                    // The first one is never smaller than the last by more than a pixel.
                    let first = pieces[0];
                    let count = format!("{} {}", pieces.len(), t("pictures", "張圖片"));
                    ui.weak(format!("{count}{}{} × {}", t(", each ", "，每張 "), first.w, first.h));
                }
            }
        });
    }

    fn start(&mut self, cx: &Cx) {
        let work = Arc::new(Work::default());
        (self.work, self.result) = (Some(work.clone()), None);
        let (file, options, window) = (self.file.clone(), self.options.clone(), cx.window.id());
        let (proxy, compression) = (cx.shared.proxy.clone(), cx.shared.settings.output.compression.clone());
        std::thread::spawn(move || {
            let folder = options.file(&file, None, &compression, |_| {
                work.done.fetch_add(1, Ordering::Relaxed);
                !work.stop.load(Ordering::Relaxed)
            });
            let result = folder.map(|folder| (folder, work.done.load(Ordering::Relaxed)));
            let _ = proxy.send_event(Command::SplitDone(window, file, result.map_err(|e| format!("{e:#}"))));
        });
    }

    fn preview(&self, ui: &mut egui::Ui, cx: &mut Cx) {
        let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let Some(Ok(Small { size: (w, h), image })) = self.loaded() else { return };
        if !cx.pictures.has(PICTURE) {
            cx.pictures.set(PICTURE, image.clone());
        }
        let place = fit(vec2(*w as f32, *h as f32) / ui.ctx().pixels_per_point(), area.shrink(2.0));
        let painter = ui.painter();
        painter.image(egui::TextureId::User(PICTURE), place, FULL, Color32::WHITE);
        let (columns, rows) = self.options.grid((*w, *h));
        // More lines than that would only hide the picture.
        if columns.len().max(rows.len()) as f32 > place.width().max(place.height()) / 3.0 {
            return;
        }
        // White on black, to be seen everywhere.
        for stroke in [Stroke::new(3.0, Color32::BLACK), Stroke::new(1.0, Color32::WHITE)] {
            for x in &columns[1..columns.len() - 1] {
                let x = place.left() + place.width() * *x as f32 / *w as f32;
                painter.line_segment([pos2(x, place.top()), pos2(x, place.bottom())], stroke);
            }
            for y in &rows[1..rows.len() - 1] {
                let y = place.top() + place.height() * *y as f32 / *h as f32;
                painter.line_segment([pos2(place.left(), y), pos2(place.right(), y)], stroke);
            }
        }
    }
}

impl Drop for SplitWindow {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Opens the window with the chosen picture.
pub fn choose(proxy: Proxy) {
    std::thread::spawn(move || {
        let dialog = rfd::FileDialog::new().add_filter(t("Pictures", "圖片"), &PICTURE_FILES);
        if let Some(file) = dialog.pick_file() {
            let _ = proxy.send_event(Command::Split(file));
        }
    });
}

impl View for SplitWindow {
    fn title(&self) -> Option<String> {
        Some(format!("PickPic — {}", t("Split a picture", "分割圖片")))
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        if self.picture.is_none() {
            self.load(cx);
        }
        let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(12));
        let before = self.options.clone();
        egui::Panel::top("file").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(t("Another picture…", "其他圖片…")).clicked() {
                    choose(cx.shared.proxy.clone());
                }
                let name = self.file.file_name().unwrap_or_default().to_string_lossy();
                ui.add(egui::Label::new(name).truncate()).on_hover_text(self.file.display().to_string());
                if let Some(Ok(Small { size: (w, h), .. })) = self.loaded() {
                    ui.weak(format!("{w} × {h}"));
                }
            });
        });
        egui::Panel::bottom("options").frame(frame).show(ui, |ui| {
            self.options(ui);
            ui.add_space(4.0);
            self.buttons(ui, cx);
        });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| self.preview(ui, cx));
        if self.options != before {
            self.result = None;
            let options = self.options.clone();
            cx.shared.send(Command::Change(Box::new(move |settings| settings.split = options)));
        }
    }
}
