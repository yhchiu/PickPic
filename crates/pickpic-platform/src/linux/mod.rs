mod cast;
mod clipboard;
mod library;
mod pipewire;
mod pod;
mod portal;
mod print;
mod sound;
mod vault;
mod wayland;
mod x11;

use crate::{Monitor, Session, WindowInfo};
use anyhow::{bail, Context as _, Result};
use pickpic_core::config::UserDirs;
use pickpic_core::{Rect, RgbaImage};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use cast::Cast;
pub use clipboard::copy_files;
pub use print::{papers, print, printer_settings, printers};
pub use sound::Sound;
pub use vault::Vault;

pub fn session() -> Session {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if set("WAYLAND_DISPLAY") {
        Session::Wayland
    } else {
        Session::X11
    }
}

/// Access to the screen. Under Wayland the X11 connection goes to XWayland and
/// only supplies the monitor layout.
pub struct Screen {
    x11: Option<x11::X11>,
    wayland: bool,
}

const WAYLAND_LIMIT: &str = "not available under Wayland; log in to an X11 (Xorg) session to use it";

impl Screen {
    pub fn open() -> Result<Self> {
        let wayland = session() == Session::Wayland;
        match x11::X11::connect() {
            Ok(x11) => Ok(Self { x11: Some(x11), wayland }),
            Err(e) if wayland => {
                log::info!("no XWayland: {e:#}");
                Ok(Self { x11: None, wayland })
            }
            Err(e) => Err(e),
        }
    }

    fn native(&self) -> Option<&x11::X11> {
        self.x11.as_ref().filter(|_| !self.wayland)
    }

    pub fn monitors(&self) -> Vec<Monitor> {
        self.x11.as_ref().map(|x| x.monitors()).unwrap_or_default()
    }

    pub(crate) fn capture_all(&self, cursor: bool) -> Result<(Rect, RgbaImage, Vec<Monitor>)> {
        let mut monitors = self.monitors();
        let logical = monitors.iter().fold(Rect::default(), |all, m| all.union(&m.rect));
        if let Some(x11) = self.native() {
            return Ok((logical, x11.capture(logical, cursor)?, monitors));
        }
        let image = wayland::screenshot(cursor)?;
        let (w, h) = image.dimensions();
        // Compositors render the picture at the highest output scale, while
        // XWayland reports logical sizes.
        let scale = if logical.w > 0 { w as f64 / logical.w as f64 } else { 1.0 };
        let plausible = !logical.is_empty() && (logical.h as f64 * scale - h as f64).abs() <= 2.0;
        if !plausible {
            let area = Rect::new(0, 0, w, h);
            return Ok((area, image, vec![Monitor { rect: area, primary: true }]));
        }
        let px = |v: i32| (v as f64 * scale).round() as i32;
        for m in &mut monitors {
            let r = m.rect.translate(-logical.x, -logical.y);
            let (x, y) = (px(r.x), px(r.y));
            m.rect = Rect::new(x, y, (px(r.right()) - x) as u32, (px(r.bottom()) - y) as u32);
        }
        Ok((Rect::new(0, 0, w, h), image, monitors))
    }

    /// Captures one region quickly and repeatedly, for recording and scrolling.
    pub fn capture(&self, rect: Rect, cursor: bool) -> Result<RgbaImage> {
        self.native().context(WAYLAND_LIMIT)?.capture(rect, cursor)
    }

    pub fn windows(&self) -> Vec<WindowInfo> {
        self.native().map(|x| x.windows()).unwrap_or_default()
    }

    pub fn active_window(&self) -> Option<WindowInfo> {
        self.native()?.active_window()
    }

    pub fn cursor(&self) -> Option<(i32, i32)> {
        self.native()?.cursor()
    }

    pub fn aim(&self, at: (i32, i32)) -> Result<()> {
        self.native().context(WAYLAND_LIMIT)?.aim(at)
    }

    pub fn scroll(&self, notches: i32) -> Result<()> {
        self.native().context(WAYLAND_LIMIT)?.scroll(notches)
    }

    /// Gives keyboard input to one of our own windows that the window manager
    /// does not control, returning what had it before.
    pub fn take_focus(&self, window: u64) -> Option<u64> {
        self.native()?.take_focus(window as u32).map(u64::from)
    }

    pub fn restore_focus(&self, previous: u64) {
        if let Some(x11) = self.native() {
            x11.restore_focus(previous as u32);
        }
    }
}

pub fn locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

/// Output already goes to the terminal here.
pub fn attach_console() {}

fn dir_from_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

pub fn user_dirs() -> UserDirs {
    let home = dir_from_env("HOME");
    let below = |path: &str| home.as_ref().map(|h| h.join(path));
    let config = dir_from_env("XDG_CONFIG_HOME").or_else(|| below(".config"));
    let named = config.as_ref().and_then(|c| std::fs::read_to_string(c.join("user-dirs.dirs")).ok());
    let pictures = named.and_then(|text| pictures_dir(&text, home.as_deref()?));
    UserDirs {
        config,
        data: dir_from_env("XDG_DATA_HOME").or_else(|| below(".local/share")),
        pictures: pictures.or_else(|| below("Pictures")),
    }
}

/// Reads the localised pictures directory from `user-dirs.dirs`.
fn pictures_dir(text: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().find_map(|line| line.trim().strip_prefix("XDG_PICTURES_DIR="))?.trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    // A directory equal to the home directory means "none".
    (path.is_absolute() && path != home).then_some(path)
}

fn autostart_file() -> Option<PathBuf> {
    Some(user_dirs().config?.join("autostart/pickpic.desktop"))
}

pub fn autostart() -> bool {
    autostart_file().is_some_and(|file| file.exists())
}

pub fn set_autostart(enabled: bool) -> Result<()> {
    let file = autostart_file().context("HOME is not set")?;
    if !enabled {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().context("the program path is not valid UTF-8")?;
    let quoted: String =
        exe.chars().flat_map(|c| if "\"`$\\".contains(c) { vec!['\\', '\\', c] } else { vec![c] }).collect();
    std::fs::create_dir_all(file.parent().context("no autostart directory")?)?;
    std::fs::write(
        &file,
        format!("[Desktop Entry]\nType=Application\nName=PickPic\nExec=\"{quoted}\" --hidden\nIcon=pickpic\nX-GNOME-Autostart-enabled=true\n"),
    )?;
    Ok(())
}

/// Desktop notification, for sessions where our own popup cannot be placed.
pub fn notify(title: &str, body: &str) -> Result<()> {
    let hints = std::collections::HashMap::<&str, zbus::zvariant::Value>::new();
    zbus::blocking::Connection::session()?.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &("PickPic", 0u32, "pickpic", title, body, Vec::<&str>::new(), hints, 5000i32),
    )?;
    Ok(())
}

/// Path of the control socket, inside a directory only this user can enter.
fn socket_path() -> Result<PathBuf> {
    let uid = unsafe { libc::getuid() };
    let dir = match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => {
            let dir = std::env::temp_dir().join(format!("pickpic-{uid}"));
            let _ = std::fs::create_dir(&dir);
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            dir
        }
    };
    let meta = std::fs::symlink_metadata(&dir).with_context(|| format!("no runtime directory {}", dir.display()))?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        bail!("{} is not private to this user", dir.display());
    }
    Ok(dir.join("pickpic.sock"))
}

/// Hands a message to the running instance. `false` means there is none.
pub fn ipc_send(message: &str) -> Result<bool> {
    let Ok(mut stream) = UnixStream::connect(socket_path()?) else { return Ok(false) };
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(message.as_bytes())?;
    Ok(true)
}

/// Receives messages from later instances on a background thread.
pub fn ipc_listen(handler: impl Fn(String) + Send + 'static) -> Result<()> {
    let path = socket_path()?;
    // Callers check for a live instance first, so a leftover socket is stale.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).with_context(|| format!("cannot listen on {}", path.display()))?;
    std::thread::Builder::new().name("ipc".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut message = String::new();
            if stream.take(64 * 1024).read_to_string(&mut message).is_ok() {
                handler(message);
            }
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_localised_pictures_directory() {
        let home = Path::new("/home/user");
        let text = "# comment\nXDG_MUSIC_DIR=\"$HOME/音樂\"\nXDG_PICTURES_DIR=\"$HOME/圖片\"\n";
        assert_eq!(pictures_dir(text, home), Some("/home/user/圖片".into()));
        assert_eq!(pictures_dir("XDG_PICTURES_DIR=\"/data/p\"", home), Some("/data/p".into()));
        assert_eq!(pictures_dir("XDG_PICTURES_DIR=\"$HOME/\"", home), None);
        assert_eq!(pictures_dir("", home), None);
    }
}
