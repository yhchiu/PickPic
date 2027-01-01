//! Shows the text that was read in a picture, to check, change and copy it.

use super::bar;
use crate::app::Command;
use crate::gui::{Cx, View, ACCENT, DANGER, ON_ACCENT};
use crate::tasks;
use egui::{Event, Key, RichText};
use pickpic_core::i18n::t;
use pickpic_core::lookup::Visit;
use pickpic_core::ocr::{self, Progress};
use std::sync::Arc;
use std::time::Duration;

pub struct TextWindow {
    state: State,
    progress: Arc<Progress>,
    /// The part of the text that was selected when a button was pressed.
    chosen: String,
}

enum State {
    Reading,
    Read {
        text: String,
        /// As it was read, to go back to.
        original: String,
        /// What the clipboard got from here.
        copied: Option<String>,
    },
    Failed(String),
    /// Says what has to be done first.
    Unavailable(String),
}

impl TextWindow {
    pub fn new(progress: Arc<Progress>) -> Self {
        Self { state: State::Reading, progress, chosen: String::new() }
    }

    pub fn unavailable(reason: String) -> Self {
        Self { state: State::Unavailable(reason), progress: Arc::default(), chosen: String::new() }
    }

    pub fn show(&mut self, text: anyhow::Result<String>, copied: bool) {
        self.state = match text {
            Ok(text) => State::Read { copied: copied.then(|| text.clone()), original: text.clone(), text },
            Err(e) => State::Failed(format!("{e:#}")),
        };
    }

    fn buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let State::Read { text, original, copied } = &mut self.state else { return };
        // Unless it is a part of the text, which the field copies by itself.
        let nothing_focused = ui.memory(|m| m.focused().is_none());
        let shortcut = nothing_focused && ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
        let button = egui::Button::new(RichText::new(t("Copy", "複製")).color(ON_ACCENT).strong()).fill(ACCENT);
        if ui.add_enabled(!text.is_empty(), button).clicked() || (shortcut && !text.is_empty()) {
            cx.shared.clipboard.set_text(text.as_str());
            *copied = Some(text.clone());
        }
        let joined = ocr::on_one_line(text);
        let hint = t("For text that was only broken for want of room", "適合因寬度不夠而被斷行的文字");
        let join = egui::Button::new(t("Join the lines", "合併成一行"));
        if ui.add_enabled(joined != *text, join).on_hover_text(hint).clicked() {
            *text = joined;
        }
        if ui.add_enabled(text != original, egui::Button::new(t("As it was read", "還原"))).clicked() {
            text.clone_from(original);
        }
        if !cx.shared.settings.sites.is_empty() {
            ui.separator();
        }
        for site in &cx.shared.settings.sites {
            let part = if self.chosen.trim().is_empty() { text.as_str() } else { self.chosen.as_str() };
            let button = egui::Button::new(site.label());
            let hint = format!(
                "{} {}\n{}",
                t("Sends the text, or the part that is selected, to", "把文字（或選取的部分）送到"),
                site.host(),
                t("Opens in the browser", "以瀏覽器開啟"),
            );
            let ready = site.is_usable() && !part.trim().is_empty();
            if !ui.add_enabled(ready, button).on_hover_text(hint).clicked() {
                continue;
            }
            match site.visit(part) {
                Visit::WithText(url) => tasks::open_external(url),
                Visit::Paste(url) => {
                    cx.shared.clipboard.set_text(part);
                    let title = t("The text was copied", "已複製文字").to_owned();
                    let detail = format!("{} {}", t("Paste it on the page of", "請貼到開啟的網頁："), site.host());
                    cx.shared.send(Command::Notify(title, detail));
                    tasks::open_external(url);
                }
            }
        }
        if copied.as_ref() == Some(text) && !text.is_empty() {
            ui.weak(t("Copied", "已複製"));
        }
    }
}

impl Drop for TextWindow {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

impl View for TextWindow {
    fn title(&self) -> Option<String> {
        Some(format!("PickPic — {}", t("Text", "文字")))
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        cx.close = ui.input(|i| i.key_pressed(Key::Escape));
        let margin = egui::Margin::symmetric(12, 8);
        let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(margin);
        if matches!(self.state, State::Read { .. }) {
            egui::Panel::bottom("buttons").frame(frame).show(ui, |ui| ui.horizontal_wrapped(|ui| self.buttons(ui, cx)));
        }
        egui::CentralPanel::default().frame(frame).show(ui, |ui| match &mut self.state {
            State::Reading => {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.35);
                    ui.label(t("Reading the text…", "辨識文字中…"));
                    ui.add_space(8.0);
                    let share = self.progress.share().unwrap_or_default();
                    bar(ui, 240.0, share, ACCENT);
                });
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            State::Read { text, original, .. } => {
                if original.is_empty() {
                    ui.weak(t("No text was found.", "找不到文字。"));
                }
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let field = egui::TextEdit::multiline(text).font(egui::FontId::proportional(15.0));
                    let field = ui.add_sized(ui.available_size(), field.frame(egui::Frame::NONE));
                    // A click on a button takes the focus away, but is about the selection.
                    let range = || egui::TextEdit::load_state(ui.ctx(), field.id)?.cursor.char_range();
                    if field.has_focus() {
                        self.chosen = range().map(|range| range.slice_str(text).to_owned()).unwrap_or_default();
                    } else if ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) {
                        self.chosen.clear();
                    }
                });
            }
            State::Failed(reason) => {
                ui.colored_label(DANGER, reason.as_str());
            }
            State::Unavailable(reason) => {
                ui.label(reason.as_str());
            }
        });
    }
}
