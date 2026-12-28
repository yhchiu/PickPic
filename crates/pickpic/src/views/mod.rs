//! The windows of the application.

pub mod annotator;
pub mod combine;
pub mod confirm;
pub mod editor;
pub mod effects;
mod live;
pub mod main;
pub mod options;
pub mod overlay;
pub mod print;
pub mod programs;
pub mod question;
pub mod send;
pub mod servers;
pub mod small;
pub mod split;
pub mod text;
pub mod tools;
pub mod transfers;
pub mod workflows;

use crate::gui::DANGER;
use egui::{pos2, vec2, Color32, Pos2, Rect, RichText, Sense};
use pickpic_core::i18n::t;
use pickpic_core::{output, RgbaImage};
use std::path::Path;
use std::sync::Arc;

/// Texture coordinates of a whole image.
pub const FULL: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// What can be opened, for file dialogs.
const PICTURE_FILES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];

/// The largest rectangle with the aspect of `size` that fits into `area`,
/// centred, never enlarged beyond `size`.
pub fn fit(size: egui::Vec2, area: Rect) -> Rect {
    let scale = (area.width() / size.x).min(area.height() / size.y).min(1.0);
    Rect::from_center_size(area.center(), size * scale)
}

/// The picture with no more than so many pixels, if it has more.
pub(crate) fn shrink(image: RgbaImage, most: egui::Vec2) -> RgbaImage {
    let (w, h) = image.dimensions();
    let scale = (most.x / w as f32).min(most.y / h as f32);
    if scale >= 1.0 {
        return image;
    }
    let size = |v: u32| ((v as f32 * scale) as u32).max(1);
    image::imageops::thumbnail(&image, size(w), size(h))
}

/// A picture as it is shown before anything is done with it, and its real size.
pub(crate) struct Small {
    pub size: (u32, u32),
    pub image: Arc<RgbaImage>,
}

impl Small {
    /// With up to so many pixels in each direction.
    pub fn load(file: &Path, most: f32) -> Result<Self, String> {
        let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
        let image = output::decode(&bytes).map_err(|e| format!("{e:#}"))?;
        Ok(Self::of(image, most))
    }

    pub fn of(image: RgbaImage, most: f32) -> Self {
        Self { size: image.dimensions(), image: Arc::new(shrink(image, vec2(most, most))) }
    }
}

/// Puts squares below what is transparent.
pub(crate) fn squares(image: &mut RgbaImage) {
    for (x, y, p) in image.enumerate_pixels_mut().filter(|(.., p)| p[3] != 255) {
        let below = if (x / 8 + y / 8) % 2 == 0 { 200 } else { 235 };
        let a = p[3] as u32;
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| ((c as u32 * a + below * (255 - a) + 127) / 255) as u8);
        *p = output::rgb(r, g, b);
    }
}

pub(crate) fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(21.0).strong());
    ui.add_space(6.0);
}

/// The same with something at the right end.
pub(crate) fn heading_with(ui: &mut egui::Ui, text: &str, end: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).size(21.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), end);
    });
    ui.add_space(6.0);
}

pub(crate) fn card(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::NONE
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::same(14));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong());
        ui.add_space(2.0);
        contents(ui);
    });
}

/// How far something is. That of egui cannot be seen on white.
pub(crate) fn bar(ui: &mut egui::Ui, width: f32, share: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, ui.visuals().widgets.inactive.bg_fill);
    let done = rect.with_max_x(egui::lerp(rect.left()..=rect.right(), share.clamp(0.0, 1.0)));
    ui.painter().rect_filled(done, 3.0, color);
}

pub(crate) fn field(ui: &mut egui::Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(text).desired_width(340.0));
    });
}

/// A field for a name that others refer to. Returns the new name once the field
/// is left; one that is empty or taken is dropped.
pub(crate) fn name_field(ui: &mut egui::Ui, key: &str, name: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    let id = ui.scope_id().with(key);
    let mut text = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| name.to_owned());
    let response = ui.add(egui::TextEdit::singleline(&mut text).desired_width(200.0));
    let wanted = text.trim();
    let free = wanted == name || !taken(wanted);
    if !free {
        ui.colored_label(DANGER, t("This name is taken", "名稱已被使用"));
    }
    if response.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return (free && !wanted.is_empty() && wanted != name).then(|| wanted.to_owned());
    }
    if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    None
}

/// A button that has to be clicked twice.
pub(crate) fn remove_button(ui: &mut egui::Ui, key: &str) -> bool {
    let id = ui.scope_id().with(key);
    let sure = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
    let label = if sure {
        RichText::new(t("Really remove?", "確定移除？")).color(DANGER)
    } else {
        t("Remove", "移除").into()
    };
    let response = ui.button(label);
    if response.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !sure));
        return sure;
    }
    if response.clicked_elsewhere() {
        ui.data_mut(|d| d.remove::<bool>(id));
    }
    false
}
