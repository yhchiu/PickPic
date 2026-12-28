//! Everything that differs between Windows, X11 and Wayland.

use anyhow::Result;
use pickpic_core::print::Layout;
use pickpic_core::{Rect, RgbaImage};
use std::sync::Arc;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

pub use imp::{
    attach_console, autostart, copy_files, ipc_listen, ipc_send, locale, notify, papers, print, printer_settings,
    printers, session, set_autostart, user_dirs, Cast, Screen, Sound, Vault,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Windows,
    X11,
    /// Clients cannot place windows, read the screen freely or inject input.
    Wayland,
}

/// What a recording can listen to; always the device chosen in the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundSource {
    /// Everything that is played.
    System,
    Microphone,
}

/// One that a printer takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Paper {
    /// For the printer.
    pub id: String,
    /// For people.
    pub name: String,
    /// In millimetres, as the printer sees it.
    pub size: (f32, f32),
}

pub struct PrintJob<'a> {
    pub printer: &'a str,
    pub paper: &'a Paper,
    pub copies: u32,
    /// Shown while it waits to be printed.
    pub title: &'a str,
    pub image: &'a RgbaImage,
    /// For the size of this paper.
    pub layout: &'a Layout,
    /// From [`printer_settings`] for this printer; may be empty.
    pub own: &'a [u8],
}

/// A monitor in desktop pixels, the coordinate system of [`Desktop::image`].
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub rect: Rect,
    pub primary: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowInfo {
    pub title: String,
    pub process: String,
    /// Visible frame, without shadows.
    pub rect: Rect,
}

/// A frozen picture of all monitors.
#[derive(Clone)]
pub struct Desktop {
    pub area: Rect,
    pub image: Arc<RgbaImage>,
    pub monitors: Vec<Monitor>,
    /// Topmost first. Empty where the system does not tell.
    pub windows: Vec<WindowInfo>,
    pub active: Option<WindowInfo>,
    pub cursor: Option<(i32, i32)>,
}

impl Desktop {
    /// Copies out part of the picture; parts outside every monitor stay black.
    pub fn crop(&self, rect: Rect) -> Option<RgbaImage> {
        let r = rect.intersect(&self.area)?;
        let (x, y) = ((r.x - self.area.x) as u32, (r.y - self.area.y) as u32);
        Some(pickpic_core::output::crop(&self.image, x, y, r.w, r.h))
    }

    /// Copies out several parts at once, see [`pickpic_core::output::gather`].
    pub fn gather(&self, parts: &[Rect]) -> Option<RgbaImage> {
        let parts: Vec<Rect> = parts.iter().map(|part| part.translate(-self.area.x, -self.area.y)).collect();
        pickpic_core::output::gather(&self.image, &parts)
    }

    pub fn monitor_at(&self, x: i32, y: i32) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.rect.contains(x, y))
    }

    /// The monitor under the pointer, or else the primary one.
    pub fn current_monitor(&self) -> Option<&Monitor> {
        self.cursor
            .and_then(|(x, y)| self.monitor_at(x, y))
            .or_else(|| self.monitors.iter().find(|m| m.primary))
            .or_else(|| self.monitors.first())
    }
}

impl Screen {
    /// Captures everything at once, so that windows and pixels are consistent.
    pub fn desktop(&self, cursor: bool) -> Result<Desktop> {
        let (area, image, monitors) = self.capture_all(cursor)?;
        Ok(Desktop {
            area,
            image: Arc::new(image),
            monitors,
            windows: self.windows(),
            active: self.active_window(),
            cursor: self.cursor(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_crop_respects_a_negative_origin() {
        let area = Rect::new(-10, 0, 20, 10);
        let image = RgbaImage::from_fn(20, 10, |x, _| pickpic_core::output::rgb(x as u8, 0, 0));
        let monitors = vec![
            Monitor { rect: Rect::new(-10, 0, 10, 10), primary: false },
            Monitor { rect: Rect::new(0, 0, 10, 10), primary: true },
        ];
        let image = Arc::new(image);
        let mut desktop = Desktop { area, image, monitors, windows: vec![], active: None, cursor: Some((-3, 2)) };
        let part = desktop.crop(Rect::new(-2, 1, 100, 3)).unwrap();
        assert_eq!((part.dimensions(), part.get_pixel(0, 0)[0]), ((12, 3), 8));
        assert!(desktop.crop(Rect::new(50, 50, 5, 5)).is_none());
        let parts = desktop.gather(&[Rect::new(-9, 1, 2, 2), Rect::new(3, 5, 1, 1)]).unwrap();
        assert_eq!((parts.dimensions(), parts.get_pixel(12, 4)[0]), ((13, 5), 13));
        assert_eq!(desktop.current_monitor().unwrap().rect.x, -10);
        desktop.cursor = None;
        assert!(desktop.current_monitor().unwrap().primary);
    }
}
