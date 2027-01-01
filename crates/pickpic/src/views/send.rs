//! Shows what is on the clipboard, or lets one write something, before it is uploaded.
//! What was copied last may well be a password.

use super::annotator::pasted;
use super::{fit, FULL};
use crate::app::{Command, Shared};
use crate::clipboard::Found;
use crate::gui::{Cx, View, ACCENT, ON_ACCENT};
use crate::tasks::Payload;
use crate::views::main::Page;
use egui::{vec2, Color32, Key, RichText};
use pickpic_core::i18n::t;
use pickpic_core::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;

const PICTURE: u64 = 1;
/// Text beyond this many characters is shown in part and cannot be changed here.
const LONG: usize = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Files,
    Picture,
    Text,
}

impl Form {
    fn label(self) -> &'static str {
        match self {
            Form::Files => t("Files", "檔案"),
            Form::Picture => t("Picture", "圖片"),
            Form::Text => t("Text", "文字"),
        }
    }
}

pub struct SendWindow {
    form: Form,
    files: Vec<PathBuf>,
    picture: Option<Arc<RgbaImage>>,
    text: String,
    /// Where to, which is only for this time.
    destination: String,
    /// Whether the clipboard has answered.
    ready: bool,
}

impl SendWindow {
    pub fn new(destination: String) -> Self {
        Self { form: Form::Text, files: Vec::new(), picture: None, text: String::new(), destination, ready: false }
    }

    pub fn show(&mut self, found: Found) {
        self.ready = true;
        self.files = found.files.into_iter().filter(|file| file.is_file()).collect();
        self.picture = found.image.map(Arc::new);
        self.text = found.text.unwrap_or_default().replace("\r\n", "\n");
        self.form = self.forms().first().copied().unwrap_or(Form::Text);
    }

    /// What there is, the most likely first.
    fn forms(&self) -> Vec<Form> {
        let there = [
            (Form::Files, !self.files.is_empty()),
            (Form::Picture, self.picture.is_some()),
            (Form::Text, !self.text.is_empty()),
        ];
        there.into_iter().filter(|(_, there)| *there).map(|(form, _)| form).collect()
    }

    fn payloads(&self) -> Vec<Payload> {
        match self.form {
            Form::Files => self.files.iter().cloned().map(Payload::File).collect(),
            Form::Picture => self.picture.iter().cloned().map(Payload::Image).collect(),
            Form::Text if self.text.trim().is_empty() => Vec::new(),
            Form::Text => vec![Payload::Text(self.text.clone())],
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let payloads = self.payloads();
        let only_pictures = self.form == Form::Text && self.destination == "Imgur";
        let ready = !payloads.is_empty() && !self.destination.is_empty() && !only_pictures;
        let button = egui::Button::new(RichText::new(t("Upload", "上傳")).color(ON_ACCENT).strong()).fill(ACCENT);
        let send = ui.add_enabled(ready, button).on_hover_text(t("Ctrl+Enter", "Ctrl+Enter"));
        let key = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        if send.clicked() || (ready && key) {
            cx.shared.send(Command::UploadTo(payloads, self.destination.clone()));
            cx.close = true;
        }
        ui.label(t("to", "到"));
        choose_destination(ui, cx.shared, &mut self.destination);
        if only_pictures {
            ui.colored_label(ui.visuals().warn_fg_color, t("Imgur takes pictures only", "Imgur 只收圖片"));
        }
    }

    fn content(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        match self.form {
            Form::Files => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    for file in &self.files {
                        let name = file.file_name().unwrap_or_default().to_string_lossy();
                        ui.label(name).on_hover_text(file.display().to_string());
                    }
                });
            }
            Form::Picture => {
                let Some(picture) = &self.picture else { return };
                if !cx.pictures.has(PICTURE) {
                    cx.pictures.set(PICTURE, picture.clone());
                }
                ui.weak(format!("{} × {}", picture.width(), picture.height()));
                let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
                let size = vec2(picture.width() as f32, picture.height() as f32) / ui.ctx().pixels_per_point();
                ui.painter().image(egui::TextureId::User(PICTURE), fit(size, rect), FULL, Color32::WHITE);
            }
            Form::Text if self.text.len() > LONG => {
                let words = t("characters, of which these are the first:", "個字元，開頭如下：");
                ui.weak(format!("{} {words}", self.text.chars().count()));
                let start: String = self.text.chars().take(2000).collect();
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| ui.label(start));
            }
            Form::Text => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let hint = t("Write or paste (Ctrl+V) what to upload", "輸入文字，或貼上 (Ctrl+V) 文字與圖片");
                    let field = egui::TextEdit::multiline(&mut self.text).font(egui::FontId::proportional(15.0));
                    let field = field.hint_text(if self.ready { hint } else { "" }).frame(egui::Frame::NONE);
                    ui.add_sized(ui.available_size(), field);
                });
            }
        }
    }
}

/// A list of the places to upload to.
pub(super) fn choose_destination(ui: &mut egui::Ui, shared: &Shared, chosen: &mut String) {
    let shown = if chosen.is_empty() { t("Choose…", "請選擇…") } else { chosen.as_str() };
    egui::ComboBox::from_id_salt("destination").width(170.0).selected_text(shown).show_ui(ui, |ui| {
        for name in destinations(shared) {
            ui.selectable_value(chosen, name.clone(), name);
        }
        ui.separator();
        if ui.button(t("Set up more…", "設定其他目的地…")).clicked() {
            shared.send(Command::ShowPage(Page::Upload));
            ui.close();
        }
    });
}

/// The names of all places to upload to that are set up.
pub(super) fn destinations(shared: &Shared) -> Vec<String> {
    let imgur = !shared.settings.upload.imgur_client_id.trim().is_empty();
    let servers = shared.settings.servers.iter().map(|server| server.name.clone());
    let uploaders = shared.uploaders.iter().map(|(_, uploader)| uploader.name.clone());
    imgur.then(|| "Imgur".to_owned()).into_iter().chain(servers).chain(uploaders).collect()
}

impl View for SendWindow {
    fn title(&self) -> Option<String> {
        Some(format!("PickPic — {}", pickpic_core::config::Action::UploadClipboard.label()))
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        cx.close = ui.input(|i| i.key_pressed(Key::Escape));
        // The field takes text by itself.
        if let Some(picture) = pasted(ui) {
            (self.picture, self.form) = (Some(Arc::new(picture)), Form::Picture);
            cx.pictures.remove(PICTURE);
        }
        let margin = egui::Margin::symmetric(12, 8);
        let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(margin);
        let forms = self.forms();
        if forms.len() > 1 {
            egui::Panel::top("forms").frame(frame).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for form in forms {
                        ui.selectable_value(&mut self.form, form, form.label());
                    }
                });
            });
        }
        egui::Panel::bottom("buttons").frame(frame).show(ui, |ui| ui.horizontal(|ui| self.buttons(ui, cx)));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| self.content(ui, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_likely_form_comes_first() {
        let dir = std::env::current_dir().unwrap();
        let mut window = SendWindow::new(String::new());
        assert!(window.payloads().is_empty());
        let picture = || Some(RgbaImage::new(2, 2));
        let text = || Some("a\r\nb".to_owned());
        window.show(Found { files: vec![dir.join("Cargo.toml")], image: picture(), text: text() });
        assert_eq!(window.forms(), [Form::Files, Form::Picture, Form::Text]);
        assert!(matches!(&window.payloads()[..], [Payload::File(file)] if file.ends_with("Cargo.toml")));
        // Folders cannot be uploaded.
        window.show(Found { files: vec![dir], image: picture(), text: text() });
        assert_eq!((window.form, window.forms().len()), (Form::Picture, 2));
        window.form = Form::Text;
        assert!(matches!(&window.payloads()[..], [Payload::Text(text)] if text == "a\nb"));
        window.show(Found { text: Some(" \n".to_owned()), ..Found::default() });
        assert!(window.payloads().is_empty());
    }
}
