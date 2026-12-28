//! Recordings under Wayland, where the desktop asks the user what a program may see.

use super::{App, Command, Shared, Style};
use crate::recorder::Control;
use crate::select::beside;
use crate::views::small::{Bar, Room};
use pickpic_core::config::{write_private, Action};
use pickpic_core::i18n::t;
use pickpic_core::Rect;
use pickpic_platform::{Cast, Desktop, Monitor, Session};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;

impl Shared {
    /// Otherwise the reason why this cannot be done here.
    pub fn supports(&self, action: Action) -> Result<(), &'static str> {
        if self.session != Session::Wayland {
            return Ok(());
        }
        match action {
            // It keeps programs from looking at the windows of others.
            Action::Scrolling | Action::Window => Err(t("Not available under Wayland", "Wayland 下無法使用")),
            Action::Record | Action::Pause if !self.sharing => Err(t(
                "Under Wayland, recording needs PipeWire 0.3 or later",
                "在 Wayland 下錄影需要 PipeWire 0.3 以上",
            )),
            _ => Ok(()),
        }
    }

    /// Whether the desktop will show the same again without a question.
    pub fn remembers_choice(&self) -> bool {
        self.session == Session::Wayland && self.paths.share_file().exists()
    }

    pub fn forget_choice(&self) {
        if let Err(e) = std::fs::remove_file(self.paths.share_file()) {
            log::warn!("cannot forget what was shared: {e}");
        }
    }
}

/// Each token is good for one time only.
fn remember(file: &Path, token: Option<String>) {
    let result = match token {
        Some(token) => write_private(file, token.as_bytes()),
        None if file.exists() => std::fs::remove_file(file).map_err(Into::into),
        None => Ok(()),
    };
    if let Err(e) = result {
        log::warn!("cannot remember what was shared: {e:#}");
    }
}

/// The one at this place in the desktop, or else the only one of this size.
fn output_at(target: &ActiveEventLoop, cast: &Cast) -> Option<MonitorHandle> {
    let outputs: Vec<_> = target.available_monitors().collect();
    let place = |output: &MonitorHandle| {
        let at = output.position().to_logical::<i32>(output.scale_factor());
        (at.x, at.y)
    };
    let known = cast.place().and_then(|rect| outputs.iter().find(|output| place(output) == (rect.x, rect.y)));
    let size = cast.size();
    let mut alike = outputs.iter().filter(|output| (output.size().width, output.size().height) == size);
    known.or_else(|| alike.next().filter(|_| alike.next().is_none())).cloned()
}

impl App {
    /// Lets the user choose what to record, which takes as long as they like.
    pub(super) fn ask_to_share(&mut self) {
        self.capturing = true;
        let record = self.active_settings().record;
        let file = self.shared.paths.share_file();
        let proxy = self.shared.proxy.clone();
        std::thread::spawn(move || {
            let token = std::fs::read_to_string(&file).ok();
            let result = Cast::ask(record.include_cursor, record.fps, token.as_deref()).map(|shared| {
                let (cast, token) = shared.unzip();
                remember(&file, token.flatten());
                cast
            });
            if matches!(&result, Ok(Some(cast)) if !cast.is_window()) {
                // The question of the desktop is still fading out.
                std::thread::sleep(Duration::from_millis(400));
            }
            let _ = proxy.send_event(Command::Shared(result));
        });
    }

    /// A window is recorded as it is. Of a monitor, the user selects a region first.
    pub(super) fn record_shared(&mut self, target: &ActiveEventLoop, cast: Cast) -> anyhow::Result<()> {
        let (w, h) = cast.size();
        let all = Rect::new(0, 0, w, h);
        if cast.is_window() {
            return self.start_job(target, Action::Record, all, Some(cast));
        }
        let desktop = Desktop {
            area: all,
            image: Arc::new(cast.capture(all)?),
            monitors: vec![Monitor { rect: all, primary: true }],
            windows: Vec::new(),
            active: None,
            cursor: None,
        };
        let output = output_at(target, &cast);
        self.cast = Some(cast);
        self.open_overlays(target, Action::Record, desktop, output);
        Ok(())
    }

    /// The recording waits if these controls have to be moved first.
    pub(super) fn open_controls(&mut self, target: &ActiveEventLoop, cast: &Cast, rect: Rect, control: &Control) {
        let scale = output_at(target, cast).map_or(1.0, |output| output.scale_factor());
        let bar: PhysicalSize<u32> = LogicalSize::new(Bar::SIZE.0, Bar::SIZE.1).to_physical(scale);
        let room = match cast.is_window() {
            true => Room::Anywhere,
            false => room(cast.size(), rect, (bar.width, bar.height), target.available_monitors().count()),
        };
        if room != Room::Anywhere {
            control.hold();
        }
        let limit = self.active_settings().record.limit_seconds;
        let attributes = self
            .attributes("PickPic recorder", Style::Floating)
            .with_inner_size(LogicalSize::new(Bar::SIZE.0, Bar::SIZE.1));
        let id = self.open(target, attributes, Box::new(Bar::new(control.clone(), limit).movable(room)));
        if id.is_none() {
            control.go();
        }
        self.job_windows.extend(id);
    }
}

/// Where the user can put the controls so that they are not recorded with this part of
/// a monitor.
fn room((w, h): (u32, u32), rect: Rect, bar: (u32, u32), monitors: usize) -> Room {
    if monitors > 1 || beside(rect, bar, &[Rect::new(0, 0, w, h)]).is_some() {
        Room::Beside
    } else {
        Room::Nowhere
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_go_where_they_are_not_recorded() {
        let (monitor, bar) = ((1280, 800), (380, 44));
        assert_eq!(room(monitor, Rect::new(100, 100, 600, 400), bar, 1), Room::Beside);
        assert_eq!(room(monitor, Rect::new(0, 0, 1280, 800), bar, 1), Room::Nowhere);
        assert_eq!(room(monitor, Rect::new(10, 10, 1260, 780), bar, 1), Room::Nowhere);
        assert_eq!(room(monitor, Rect::new(0, 0, 1280, 800), bar, 2), Room::Beside);
    }

    #[test]
    fn each_token_is_used_once() {
        let dir = std::env::temp_dir().join(format!("pickpic-share-{}", std::process::id()));
        let file = dir.join("shared-screen");
        remember(&file, None);
        assert!(!file.exists());
        remember(&file, Some("one".into()));
        remember(&file, Some("two".into()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
        remember(&file, None);
        assert!(!file.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
