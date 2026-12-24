//! The page with small tools: making QR codes and checking files.

use super::{card, fit, heading, FULL};
use crate::app::{Command, Proxy, Shared};
use crate::gui::{Cx, ACCENT, DANGER};
use crate::raster::Pictures;
use crate::tasks::Meta;
use egui::{vec2, Color32, FontId, RichText, Sense, StrokeKind};
use pickpic_core::checksum::{Checksums, Kind, Progress, Verdict};
use pickpic_core::config::AfterCapture;
use pickpic_core::i18n::t;
use pickpic_core::{qr, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Kept while the main window is open.
#[derive(Default)]
pub struct Tools {
    code: Code,
    checks: Checks,
}

impl Tools {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("Tools", "小工具"));
        card(ui, t("Make a QR code", "產生 QR Code"), |ui| self.code.ui(ui, cx.shared, cx.pictures));
        ui.add_space(6.0);
        card(ui, t("Checksums of a file", "檔案雜湊"), |ui| self.checks.ui(ui, cx.shared));
    }

    /// `other` for the file to compare with.
    pub fn check(&mut self, file: PathBuf, other: bool) {
        self.checks.start(file, other);
    }
}

const CODE: u64 = u64::MAX - 1;

#[derive(Default)]
struct Code {
    text: String,
    /// For the text it was made of.
    made: Option<(String, Result<Arc<RgbaImage>, String>)>,
}

impl Code {
    fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared, pictures: &mut Pictures) {
        const SIDE: f32 = 168.0;
        ui.horizontal(|ui| {
            let width = ui.available_width() - SIDE - 14.0;
            ui.vertical(|ui| {
                ui.set_width(width);
                let hint = t("A link or any other text", "網址或任何文字");
                let area = egui::ScrollArea::vertical().id_salt("text").max_height(92.0).min_scrolled_height(92.0);
                area.show(ui, |ui| {
                    let field = egui::TextEdit::multiline(&mut self.text).hint_text(hint).desired_rows(5);
                    ui.add(field.desired_width(width));
                });
                self.update(pictures);
                ui.horizontal(|ui| self.buttons(ui, shared));
                if let Some((_, Err(reason))) = &self.made {
                    ui.colored_label(DANGER, reason);
                }
            });
            let (area, _) = ui.allocate_exact_size(vec2(SIDE, SIDE), Sense::hover());
            match &self.made {
                Some((_, Ok(code))) => {
                    let size = vec2(code.width() as f32, code.height() as f32);
                    ui.painter().image(egui::TextureId::User(CODE), fit(size, area), FULL, Color32::WHITE);
                }
                _ => {
                    let line = ui.visuals().widgets.noninteractive.bg_stroke;
                    ui.painter().rect_stroke(area, 6.0, line, StrokeKind::Inside);
                }
            }
        });
    }

    fn update(&mut self, pictures: &mut Pictures) {
        if self.made.as_ref().is_some_and(|(text, _)| *text == self.text) {
            return;
        }
        if self.text.is_empty() {
            self.made = None;
            return;
        }
        let code = qr::encode(&self.text, 8).map(Arc::new).map_err(|e| format!("{e:#}"));
        if let Ok(code) = &code {
            pictures.set(CODE, code.clone());
        }
        self.made = Some((self.text.clone(), code));
    }

    fn buttons(&self, ui: &mut egui::Ui, shared: &mut Shared) {
        let code = self.made.as_ref().and_then(|(_, code)| code.as_ref().ok());
        let mut button = |label: &str| ui.add_enabled(code.is_some(), egui::Button::new(label)).clicked();
        let (copy, save) = (button(t("Copy", "複製")), button(t("Save as…", "另存新檔…")));
        let pin = button(t("Pin", "釘選"));
        let Some(code) = code.cloned() else { return };
        if copy {
            shared.clipboard.set_image(code);
        } else if save {
            shared.send(Command::SaveAs(code, Meta::default(), String::new()));
        } else if pin {
            let tasks = AfterCapture { pin: true, ..AfterCapture::NOTHING };
            shared.send(Command::Finish(code, Meta::default(), tasks));
        }
    }
}

/// The checksums of a file, worked out by a thread of its own.
struct Work {
    file: PathBuf,
    progress: Arc<Progress>,
    result: Arc<OnceLock<Result<Checksums, String>>>,
}

impl Work {
    fn start(file: PathBuf) -> Self {
        let work = Self { file: file.clone(), progress: Arc::default(), result: Arc::default() };
        let (progress, result) = (work.progress.clone(), work.result.clone());
        std::thread::spawn(move || {
            let sums = Checksums::of_file(&file, &progress).map_err(|e| format!("{e:#}"));
            let _ = result.set(sums);
        });
        work
    }

    /// The name, and what is known about the file so far.
    fn ui(&self, ui: &mut egui::Ui) {
        let name = self.file.file_name().unwrap_or(self.file.as_os_str()).to_string_lossy();
        ui.add(egui::Label::new(RichText::new(name).strong()).truncate())
            .on_hover_text(self.file.display().to_string());
        match self.result.get() {
            None => {
                let bar = egui::ProgressBar::new(self.progress.share());
                ui.add(bar.desired_width(240.0).desired_height(8.0).fill(ACCENT));
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            }
            Some(Err(reason)) => {
                ui.colored_label(DANGER, reason);
            }
            Some(Ok(_)) => {}
        }
    }

    fn sums(&self) -> Option<&Checksums> {
        self.result.get()?.as_ref().ok()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

#[derive(Default)]
struct Checks {
    file: Option<Work>,
    other: Option<Work>,
    expected: String,
}

impl Checks {
    fn start(&mut self, file: PathBuf, other: bool) {
        let place = if other { &mut self.other } else { &mut self.file };
        *place = Some(Work::start(file));
    }

    fn ui(&mut self, ui: &mut egui::Ui, shared: &Shared) {
        ui.horizontal(|ui| {
            if ui.button(t("Choose a file…", "選擇檔案…")).clicked() {
                choose(&shared.proxy, false);
            }
            match &self.file {
                Some(work) => work.ui(ui),
                None => drop(ui.weak(t("or drop one on this window", "或把檔案拖進這個視窗"))),
            }
        });
        let Some(sums) = self.file.as_ref().and_then(Work::sums) else { return };
        let font = FontId::monospace(12.5);
        egui::Grid::new("sums").num_columns(3).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            for (kind, value) in &sums.values {
                ui.label(kind.label());
                if ui.small_button(t("Copy", "複製")).clicked() {
                    shared.clipboard.set_text(value.as_str());
                }
                ui.add(egui::Label::new(RichText::new(value).font(font.clone())).wrap());
                ui.end_row();
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(t("Compare with", "核對"));
            let hint = t("paste the expected checksum", "貼上預期的雜湊值");
            if ui.add(egui::TextEdit::singleline(&mut self.expected).hint_text(hint).desired_width(400.0)).changed() {
                self.other = None;
            }
            if ui.button(t("Another file…", "另一個檔案…")).clicked() {
                choose(&shared.proxy, true);
            }
        });
        if let Some(other) = &self.other {
            ui.horizontal(|ui| other.ui(ui));
            if let Some(other) = other.sums() {
                self.expected = other.get(Kind::Sha256).to_owned();
            }
        }
        if self.expected.trim().is_empty() || self.other.as_ref().is_some_and(|other| other.sums().is_none()) {
            return;
        }
        let (color, text) = match sums.compare(&self.expected) {
            Verdict::Same(kind) => (ACCENT, format!("{} ({})", t("The same", "相符"), kind.label())),
            Verdict::Different(kind) => (DANGER, format!("{} ({})", t("Different", "不相符"), kind.label())),
            Verdict::Unclear => {
                (ui.visuals().weak_text_color(), t("This is not a checksum", "這不是雜湊值").to_owned())
            }
        };
        ui.label(RichText::new(text).color(color).strong());
    }
}

fn choose(proxy: &Proxy, other: bool) {
    let proxy = proxy.clone();
    std::thread::spawn(move || {
        if let Some(file) = rfd::FileDialog::new().pick_file() {
            let _ = proxy.send_event(Command::CheckFile(file, other));
        }
    });
}

/// Prints the checksums of a file, in the way of the programs in coreutils.
pub fn print(file: &Path) -> anyhow::Result<()> {
    let sums = Checksums::of_file(file, &Progress::default())?;
    for (kind, value) in &sums.values {
        println!("{:<8} {value}", kind.label());
    }
    Ok(())
}
