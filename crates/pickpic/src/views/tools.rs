//! The page with small tools: auto capture, making QR codes, checking files and
//! combining pictures.

use super::{bar, card, combine, fit, heading, split, FULL};
use crate::app::auto::{nothing_new, spoken};
use crate::app::{Command, Proxy, Shared};
use crate::gui::{Cx, ACCENT, DANGER, ON_ACCENT};
use crate::raster::Pictures;
use crate::tasks::Meta;
use egui::{vec2, Color32, FontId, RichText, Sense, StrokeKind};
use pickpic_core::checksum::{Checksums, Kind, Progress, Verdict};
use pickpic_core::config::{Action, AfterCapture, AutoCapture, Settings, Trigger};
use pickpic_core::i18n::t;
use pickpic_core::{qr, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Kept while the main window is open.
#[derive(Default)]
pub struct Tools {
    code: Code,
    checks: Checks,
}

impl Tools {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        heading(ui, t("Tools", "小工具"));
        card(ui, t("Auto capture", "定時自動擷取"), |ui| auto_capture(ui, cx.shared));
        ui.add_space(6.0);
        card(ui, t("Make a QR code", "產生 QR Code"), |ui| self.code.ui(ui, cx.shared, cx.pictures));
        ui.add_space(6.0);
        card(ui, t("Checksums of a file", "檔案雜湊"), |ui| self.checks.ui(ui, cx.shared));
        ui.add_space(6.0);
        card(ui, t("Combine pictures", "合併圖片"), |ui| {
            ui.horizontal(|ui| {
                if ui.button(t("Choose pictures…", "選擇圖片…")).clicked() {
                    combine::choose(cx.shared.proxy.clone());
                }
                let text = t("joins them below each other or side by side", "上下或左右拼成一張");
                ui.weak(text);
            });
        });
        ui.add_space(6.0);
        card(ui, t("Split a picture", "分割圖片"), |ui| {
            ui.horizontal(|ui| {
                if ui.button(t("Choose a picture…", "選擇圖片…")).clicked() {
                    split::choose(cx.shared.proxy.clone());
                }
                ui.weak(t("cuts it into several, such as pages or squares", "切成好幾張，例如一頁一頁或九宮格"));
            });
        });
    }

    /// `other` for the file to compare with.
    pub fn check(&mut self, file: PathBuf, other: bool) {
        self.checks.start(file, other);
    }
}

fn auto_capture(ui: &mut egui::Ui, shared: &mut Shared) {
    let trigger = Trigger::Action(Action::AutoCapture);
    if let Some(auto) = &shared.auto {
        ui.horizontal(|ui| {
            if ui.button(t("Stop", "停止")).clicked() {
                shared.send(Command::RunAsIs(trigger));
            }
            let schedule = &auto.schedule;
            let count = format!("{} {}", schedule.taken(), t("pictures", "張圖片"));
            let mut text = format!("{} · {count}", auto.label());
            if schedule.skipped() > 0 {
                text += &format!(" · {}", nothing_new(schedule.skipped()));
            }
            if let Some(due) = schedule.due() {
                let left = due.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u32;
                if left > 0 {
                    text += &format!(" · {} {}", t("next in", "下一張："), spoken(left));
                }
            }
            ui.label(text);
        });
        if let Some(failure) = &auto.failure {
            ui.colored_label(DANGER, failure);
        }
        return ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
    let able: Vec<Action> = Action::ALL.into_iter().filter(|action| shared.supports(*action).is_ok()).collect();
    let Settings { auto_capture: auto, workflows, .. } = &mut shared.settings;
    let label = |action: Action| match action {
        Action::Region => t("Region, chosen at the start", "區域，開始時選取"),
        other => other.label(),
    };
    ui.horizontal(|ui| {
        ui.label(t("Capture", "擷取"));
        let chosen = if auto.workflow.is_empty() { label(auto.action).to_owned() } else { auto.workflow.clone() };
        egui::ComboBox::from_id_salt("what").width(210.0).selected_text(chosen).show_ui(ui, |ui| {
            for action in Action::ALL.into_iter().filter(|a| a.repeats() && *a != Action::LastRegion) {
                let selected = auto.workflow.is_empty() && auto.action == action;
                let entry = egui::Button::selectable(selected, label(action));
                if ui.add_enabled(able.contains(&action), entry).clicked() {
                    (auto.action, auto.workflow) = (action, String::new());
                }
            }
            for workflow in workflows.iter().filter(|w| w.action.repeats()) {
                ui.selectable_value(&mut auto.workflow, workflow.name.clone(), &workflow.name);
            }
        });
        ui.add_space(10.0);
        ui.label(t("every", "每隔"));
        let range = 1..=AutoCapture::LONGEST;
        ui.add(egui::DragValue::new(&mut auto.interval_seconds).range(range).suffix(t(" s", " 秒")));
        if auto.interval_seconds >= 60 {
            ui.weak(format!("= {}", spoken(auto.interval_seconds)));
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("End after", "張數上限"));
        let limit = egui::DragValue::new(&mut auto.limit).range(0..=100_000);
        ui.add(limit.suffix(t(" pictures", " 張")));
        ui.weak(t("0 goes on until you stop it", "0 表示直到手動停止"));
    });
    ui.horizontal(|ui| {
        let label = t("Skip pictures without changes", "略過沒有變化的畫面");
        let hint = t("Compared with the last picture that was saved", "和上一張存下的圖片比較");
        ui.checkbox(&mut auto.skip_unchanged, label).on_hover_text(hint);
        if auto.skip_unchanged {
            ui.add_space(10.0);
            ui.label(t("Ignore changes up to", "忽略的變化不超過"));
            let share = egui::DragValue::new(&mut auto.ignored_percent).range(0.0..=50.0).speed(0.02);
            let hint = t(
                "Part of the picture. A little is needed for clocks and blinking cursors; 0 notices every pixel.",
                "佔畫面的比例。時鐘、閃爍的游標需要一點容許值；0 表示一個像素也算。",
            );
            ui.add(share.max_decimals(2).suffix(" %")).on_hover_text(hint);
        }
    });
    ui.weak(t(
        "Captures are saved with image effects, external programs and uploads as set. They are not copied, and no window or notification appears.",
        "會存檔，並照設定套用圖片效果、執行外部程式與上傳；不會複製，也不會開視窗或通知。",
    ));
    let start = egui::Button::new(RichText::new(t("Start", "開始")).color(ON_ACCENT).strong()).fill(ACCENT);
    if ui.add(start).clicked() {
        shared.send(Command::Run(trigger));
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
                bar(ui, 240.0, self.progress.share(), ACCENT);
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
