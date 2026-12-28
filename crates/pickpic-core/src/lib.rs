//! Platform-independent logic. Nothing in this crate opens a window or talks to
//! the display server, so all of it is testable on a headless machine.

pub mod annotate;
pub mod batch;
pub mod checksum;
pub mod clock;
pub mod colors;
pub mod combine;
pub mod config;
pub mod effects;
pub mod figures;
pub mod geom;
pub mod history;
pub mod i18n;
pub mod lookup;
pub mod naming;
pub mod numbering;
pub mod ocr;
pub mod output;
pub mod parts;
pub mod preset;
pub mod print;
pub mod program;
pub mod qr;
pub mod record;
pub mod scale;
pub mod schedule;
pub mod server;
pub mod sound;
pub mod spacing;
pub mod split;
pub mod stamps;
pub mod stitch;
pub mod text;
pub mod timezone;
pub mod transfer;
pub mod trim;
pub mod upload;

pub use geom::Rect;
pub use image::RgbaImage;
