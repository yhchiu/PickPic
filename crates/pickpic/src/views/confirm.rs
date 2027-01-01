//! Shows what a capture would upload, and where to, before anything is sent.

use super::send::{choose_destination, destinations};
use super::{fit, squares, Small, FULL};
use crate::gui::{Cx, View, ACCENT, ON_ACCENT};
use crate::tasks::{self, Payload};
use egui::{vec2, Align, Color32, Key, Label, Layout, RichText};
use pickpic_core::config::Settings;
use pickpic_core::history::Entry;
use pickpic_core::i18n::t;
use pickpic_core::{naming, transfer, RgbaImage};
use std::path::Path;
use std::sync::Arc;
use winit::window::WindowLevel;

const PICTURE: u64 = 1;
/// The longest side of what is shown, in pixels.
const MOST: f32 = 1600.0;

/// An upload that nobody has agreed to yet.
#[derive(Clone)]
pub struct Proposal {
    pub payload: Payload,
    /// Its place in the history. What is not saved gets there once it is uploaded.
    pub entry: Result<i64, Entry>,
    /// For the names of the file and its folder.
    pub names: naming::Context,
    pub settings: Settings,
    /// Whether to tell what became of it if it is not uploaded.
    pub notify: bool,
    /// Whether it is lost if it is not uploaded.
    pub fleeting: bool,
}

/// What can be seen of it.
pub enum Preview {
    Loading,
    Picture(Small),
    /// A film, for example.
    Nothing,
}

pub struct ConfirmWindow {
    proposal: Proposal,
    /// Where to, which is only for this time.
    destination: String,
    agreed: bool,
    preview: Preview,
}

impl ConfirmWindow {
    pub const SIZE: (f64, f64) = (580.0, 460.0);

    pub fn new(proposal: Proposal) -> Self {
        let destination = proposal.settings.upload.destination.clone();
        Self { proposal, destination, agreed: false, preview: Preview::Loading }
    }

    pub fn show(&mut self, preview: Preview) {
        self.preview = preview;
    }

    /// The place to upload it to, if that is what the user wants. To be asked when the
    /// window closes.
    pub fn decision(&self) -> (Proposal, Option<String>) {
        (self.proposal.clone(), self.agreed.then(|| self.destination.clone()))
    }

    /// A small picture of it, if there is one.
    pub fn picture(&self) -> Option<Arc<RgbaImage>> {
        if let Preview::Picture(small) = &self.preview {
            Some(small.image.clone())
        } else {
            None
        }
    }

    fn file(&self) -> Option<&Path> {
        if let Payload::File(path) = &self.proposal.payload {
            Some(path)
        } else {
            None
        }
    }

    /// Name, dimensions and size, as far as they are known.
    fn details(&self) -> String {
        let file = self.file();
        let name = file.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned());
        let size = match (&self.preview, &self.proposal.payload) {
            (Preview::Picture(small), _) => Some(small.size),
            (_, Payload::Image(image)) => Some(image.dimensions()),
            _ => None,
        };
        let bytes = file.and_then(|path| path.metadata().ok()).map(|data| transfer::amount(data.len()));
        [name, size.map(|(w, h)| format!("{w} × {h}")), bytes].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    fn show_picture(&self, ui: &mut egui::Ui, cx: &mut Cx) {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        let words = match &self.preview {
            Preview::Picture(small) => {
                if !cx.pictures.has(PICTURE) {
                    cx.pictures.set(PICTURE, small.image.clone());
                }
                let size = vec2(small.size.0 as f32, small.size.1 as f32) / ui.ctx().pixels_per_point();
                ui.painter().image(egui::TextureId::User(PICTURE), fit(size, rect), FULL, Color32::WHITE);
                return;
            }
            Preview::Loading => return,
            Preview::Nothing => t("This file cannot be shown here", "這裡無法顯示這個檔案"),
        };
        let font = egui::FontId::proportional(14.0);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, words, font, ui.visuals().weak_text_color());
    }

    /// Returns whether it is over.
    fn buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx) -> bool {
        let button = egui::Button::new(RichText::new(t("Upload", "上傳")).color(ON_ACCENT).strong()).fill(ACCENT);
        let mut cancelled = false;
        ui.horizontal(|ui| {
            // A name may belong to a place that is not there any more.
            let known = destinations(cx.shared).contains(&self.destination);
            let send = ui.add_enabled(known, button).on_hover_text("Ctrl+Enter");
            // Enter alone ends the selection of a region, and may still be held.
            let key = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
            self.agreed = send.clicked() || (known && key);
            ui.label(t("to", "到"));
            choose_destination(ui, cx.shared, &mut self.destination);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                cancelled = ui.button(t("Cancel", "取消")).on_hover_text("Esc").clicked();
            });
        });
        self.agreed || cancelled
    }
}

/// Reads or shrinks what is to be uploaded, which may take a moment.
pub fn preview(payload: &Payload, image: Option<Arc<RgbaImage>>) -> impl FnOnce() -> Preview + Send + 'static {
    let file = if let Payload::File(path) = payload { Some(path.clone()) } else { None };
    move || {
        let small = match (image, file) {
            (Some(image), _) => Some(Small::of((*image).clone(), MOST)),
            (None, Some(file)) => Small::load(&file, MOST).ok(),
            (None, None) => None,
        };
        small.map_or(Preview::Nothing, |mut small| {
            squares(Arc::make_mut(&mut small.image));
            Preview::Picture(small)
        })
    }
}

impl View for ConfirmWindow {
    fn title(&self) -> Option<String> {
        Some(format!("PickPic — {}", t("Upload", "上傳")))
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let margin = egui::Margin::symmetric(16, 10);
        let frame = egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(margin);
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        egui::Panel::top("what").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Upload this?", "要上傳嗎？")).size(16.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let file = self.file().map(Path::to_owned);
                    if let Some(file) = file {
                        let hint = t("With the usual program", "以預設的程式開啟");
                        if ui.button(t("Open the file", "開啟檔案")).on_hover_text(hint).clicked() {
                            tasks::open_external(file);
                            // It should not cover the other program.
                            cx.window.set_window_level(WindowLevel::Normal);
                        }
                    }
                });
            });
            ui.add(Label::new(RichText::new(self.details()).weak()).truncate());
        });
        let over = egui::Panel::bottom("buttons")
            .frame(frame)
            .show(ui, |ui| {
                if self.proposal.fleeting {
                    ui.weak(t(
                        "It is not saved to a file. If you cancel, it is gone.",
                        "這張圖片沒有存成檔案，取消後就不會保留。",
                    ));
                }
                self.buttons(ui, cx)
            })
            .inner;
        egui::CentralPanel::default().frame(frame).show(ui, |ui| self.show_picture(ui, cx));
        cx.close = over || escape;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(payload: Payload) -> Proposal {
        let mut settings = Settings::default();
        settings.upload.destination = "Files".into();
        let names = naming::Context::now(4, 2, pickpic_core::timezone::Zone::System);
        Proposal { payload, entry: Err(Entry::default()), names, settings, notify: true, fleeting: true }
    }

    #[test]
    fn nothing_is_agreed_to_at_first() {
        let window = ConfirmWindow::new(proposal(Payload::Image(Arc::new(RgbaImage::new(4, 2)))));
        assert_eq!((window.details().as_str(), window.destination.as_str()), ("4 × 2", "Files"));
        assert!(window.decision().1.is_none());
    }

    #[test]
    fn films_have_no_picture_but_a_name() {
        let file = std::env::current_dir().unwrap().join("Cargo.toml");
        let payload = Payload::File(file);
        assert!(matches!(preview(&payload, None)(), Preview::Nothing));
        let mut window = ConfirmWindow::new(proposal(payload));
        window.show(Preview::Nothing);
        assert!(window.details().starts_with("Cargo.toml · "), "{}", window.details());
        let image = Arc::new(RgbaImage::new(3200, 100));
        let Preview::Picture(small) = preview(&Payload::Image(image.clone()), Some(image))() else { panic!() };
        assert_eq!((small.size, small.image.dimensions()), ((3200, 100), (1600, 50)));
    }
}
