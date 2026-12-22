//! The windows of the application.

pub mod editor;
pub mod main;
pub mod overlay;
pub mod small;

use egui::{pos2, Pos2, Rect};

/// Texture coordinates of a whole image.
pub const FULL: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// The largest rectangle with the aspect of `size` that fits into `area`,
/// centred, never enlarged beyond `size`.
pub fn fit(size: egui::Vec2, area: Rect) -> Rect {
    let scale = (area.width() / size.x).min(area.height() / size.y).min(1.0);
    Rect::from_center_size(area.center(), size * scale)
}
