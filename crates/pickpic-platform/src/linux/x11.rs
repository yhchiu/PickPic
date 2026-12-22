use crate::{Monitor, WindowInfo};
use anyhow::{ensure, Context as _, Result};
use pickpic_core::{output::rgb, Rect, RgbaImage};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST_STACKING,
        _NET_CURRENT_DESKTOP,
        _NET_FRAME_EXTENTS,
        _GTK_FRAME_EXTENTS,
        _NET_WM_DESKTOP,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        UTF8_STRING,
    }
}

pub struct X11 {
    conn: RustConnection,
    root: Window,
    size: (u16, u16),
    atoms: Atoms,
}

impl X11 {
    pub fn connect() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None).context("cannot connect to the X server")?;
        let screen = &conn.setup().roots[screen];
        let (root, size) = (screen.root, (screen.width_in_pixels, screen.height_in_pixels));
        let atoms = Atoms::new(&conn)?.reply()?;
        // Extensions must be told which version the client speaks.
        conn.xfixes_query_version(5, 0)?.reply().context("XFIXES is missing")?;
        Ok(Self { conn, root, size, atoms })
    }

    pub fn monitors(&self) -> Vec<Monitor> {
        let query = || -> Result<Vec<Monitor>> {
            let version = self.conn.randr_query_version(1, 5)?.reply()?;
            ensure!((version.major_version, version.minor_version) >= (1, 5), "RandR is too old");
            let reply = self.conn.randr_get_monitors(self.root, true)?.reply()?;
            Ok(reply
                .monitors
                .iter()
                .filter(|m| m.width > 0 && m.height > 0)
                .map(|m| Monitor {
                    rect: Rect::new(m.x as i32, m.y as i32, m.width as u32, m.height as u32),
                    primary: m.primary,
                })
                .collect())
        };
        match query() {
            Ok(monitors) if !monitors.is_empty() => monitors,
            _ => {
                // The size may have changed since we connected.
                let size = self.conn.get_geometry(self.root).ok().and_then(|c| c.reply().ok());
                let (w, h) = size.map_or(self.size, |g| (g.width, g.height));
                vec![Monitor { rect: Rect::new(0, 0, w as u32, h as u32), primary: true }]
            }
        }
    }

    pub fn capture(&self, rect: Rect, cursor: bool) -> Result<RgbaImage> {
        let root = self.conn.get_geometry(self.root)?.reply()?;
        let bounds = Rect::new(0, 0, root.width as u32, root.height as u32);
        let visible = rect.intersect(&bounds).context("the region is outside the screen")?;
        let reply = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                visible.x as i16,
                visible.y as i16,
                visible.w as u16,
                visible.h as u16,
                u32::MAX,
            )?
            .reply()
            .context("the X server refused the capture")?;
        let setup = self.conn.setup();
        let bits = setup.pixmap_formats.iter().find(|f| f.depth == reply.depth).map_or(0, |f| f.bits_per_pixel);
        ensure!(
            bits == 32 && reply.depth >= 24 && setup.image_byte_order == ImageOrder::LSB_FIRST,
            "unsupported screen format: depth {}, {bits} bits per pixel",
            reply.depth
        );
        let mut data = reply.data;
        for p in data.as_chunks_mut::<4>().0 {
            // A 30-bit screen packs 10 bits per channel.
            if reply.depth == 30 {
                let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                p.copy_from_slice(&[(v >> 22) as u8, (v >> 12) as u8, (v >> 2) as u8, 255]);
            } else {
                p.swap(0, 2);
                p[3] = 255;
            }
        }
        let mut image = RgbaImage::from_raw(visible.w, visible.h, data).context("short reply from the X server")?;
        if cursor {
            if let Err(e) = self.draw_cursor(&mut image, visible) {
                log::warn!("cannot capture the pointer: {e:#}");
            }
        }
        if visible == rect {
            return Ok(image);
        }
        let mut padded = RgbaImage::from_pixel(rect.w, rect.h, rgb(0, 0, 0));
        for (x, y, p) in image.enumerate_pixels() {
            padded.put_pixel(x + (visible.x - rect.x) as u32, y + (visible.y - rect.y) as u32, *p);
        }
        Ok(padded)
    }

    fn draw_cursor(&self, image: &mut RgbaImage, area: Rect) -> Result<()> {
        let cursor = self.conn.xfixes_get_cursor_image()?.reply()?;
        let left = cursor.x as i32 - cursor.xhot as i32 - area.x;
        let top = cursor.y as i32 - cursor.yhot as i32 - area.y;
        for (i, argb) in cursor.cursor_image.iter().enumerate() {
            let x = left + (i % cursor.width as usize) as i32;
            let y = top + (i / cursor.width as usize) as i32;
            if x < 0 || y < 0 || x >= image.width() as i32 || y >= image.height() as i32 {
                continue;
            }
            let [b, g, r, a] = argb.to_le_bytes();
            let under = image.get_pixel_mut(x as u32, y as u32);
            for (dst, src) in under.0.iter_mut().zip([r, g, b]) {
                *dst = (src as u32 + *dst as u32 * (255 - a as u32) / 255).min(255) as u8;
            }
        }
        Ok(())
    }

    fn property(&self, window: Window, name: Atom, kind: impl Into<Atom>) -> Option<GetPropertyReply> {
        let reply = self.conn.get_property(false, window, name, kind, 0, 16384).ok()?.reply().ok()?;
        (reply.value_len > 0).then_some(reply)
    }

    fn cardinals(&self, window: Window, name: Atom, kind: AtomEnum) -> Vec<u32> {
        self.property(window, name, kind).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }

    pub fn windows(&self) -> Vec<WindowInfo> {
        let mut list = self.cardinals(self.root, self.atoms._NET_CLIENT_LIST_STACKING, AtomEnum::WINDOW);
        if list.is_empty() {
            // No (modern) window manager: all top-level windows, bottom first.
            let tree = self.conn.query_tree(self.root).ok().and_then(|c| c.reply().ok());
            list = tree.map(|t| t.children).unwrap_or_default();
        }
        let desktop = self.cardinals(self.root, self.atoms._NET_CURRENT_DESKTOP, AtomEnum::CARDINAL);
        list.into_iter()
            .rev()
            .filter(|w| {
                let on = self.cardinals(*w, self.atoms._NET_WM_DESKTOP, AtomEnum::CARDINAL);
                let state = self.cardinals(*w, self.atoms._NET_WM_STATE, AtomEnum::ATOM);
                let elsewhere = matches!((desktop.first(), on.first()), (Some(d), Some(o)) if d != o && *o != u32::MAX);
                !elsewhere && !state.contains(&self.atoms._NET_WM_STATE_HIDDEN)
            })
            .filter_map(|w| self.describe(w))
            .collect()
    }

    pub fn active_window(&self) -> Option<WindowInfo> {
        let active = self.cardinals(self.root, self.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW);
        self.describe(*active.first().filter(|w| **w != 0)?)
    }

    fn describe(&self, window: Window) -> Option<WindowInfo> {
        let attributes = self.conn.get_window_attributes(window).ok()?.reply().ok()?;
        if attributes.map_state != MapState::VIEWABLE || attributes.class != WindowClass::INPUT_OUTPUT {
            return None;
        }
        let geometry = self.conn.get_geometry(window).ok()?.reply().ok()?;
        let origin = self.conn.translate_coordinates(window, self.root, 0, 0).ok()?.reply().ok()?;
        let mut rect =
            Rect::new(origin.dst_x as i32, origin.dst_y as i32, geometry.width as u32, geometry.height as u32);
        // Order: left, right, top, bottom.
        let frame = self.cardinals(window, self.atoms._NET_FRAME_EXTENTS, AtomEnum::CARDINAL);
        let shadow = self.cardinals(window, self.atoms._GTK_FRAME_EXTENTS, AtomEnum::CARDINAL);
        if let [l, r, t, b] = shadow[..] {
            rect = Rect::new(
                rect.x + l as i32,
                rect.y + t as i32,
                rect.w.saturating_sub(l + r),
                rect.h.saturating_sub(t + b),
            );
        } else if let [l, r, t, b] = frame[..] {
            rect = Rect::new(rect.x - l as i32, rect.y - t as i32, rect.w + l + r, rect.h + t + b);
        }
        if rect.w < 4 || rect.h < 4 {
            return None;
        }
        let title = self
            .property(window, self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING)
            .or_else(|| self.property(window, AtomEnum::WM_NAME.into(), AtomEnum::ANY))
            .map(|r| String::from_utf8_lossy(&r.value).into_owned())
            .unwrap_or_default();
        let pid = self.cardinals(window, self.atoms._NET_WM_PID, AtomEnum::CARDINAL);
        let process = pid
            .first()
            .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .map(|name| name.trim().to_owned())
            .unwrap_or_default();
        Some(WindowInfo { title, process, rect })
    }

    pub fn cursor(&self) -> Option<(i32, i32)> {
        let pointer = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        Some((pointer.root_x as i32, pointer.root_y as i32))
    }

    /// Points the mouse wheel at whatever is at this place.
    pub fn aim(&self, at: (i32, i32)) -> Result<()> {
        self.conn.warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, at.0 as i16, at.1 as i16)?;
        self.conn.sync()?;
        Ok(())
    }

    /// Turns the mouse wheel; positive is down.
    pub fn scroll(&self, notches: i32) -> Result<()> {
        let button = if notches > 0 { 5 } else { 4 };
        for _ in 0..notches.unsigned_abs() {
            for event in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
                self.conn.xtest_fake_input(event, button, 0, self.root, 0, 0, 0)?;
            }
        }
        self.conn.sync()?;
        Ok(())
    }

    pub fn take_focus(&self, window: Window) -> Option<Window> {
        let previous = self.conn.get_input_focus().ok()?.reply().ok()?.focus;
        // Setting the focus fails until the server has made the window viewable.
        for _ in 0..50 {
            let set = self.conn.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME).ok()?;
            if set.check().is_ok() {
                return Some(previous);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        log::warn!("cannot focus the selection window; keyboard shortcuts will not work in it");
        None
    }

    pub fn restore_focus(&self, window: Window) {
        // The window may have closed meanwhile; that error is harmless.
        if let Ok(cookie) = self.conn.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME) {
            let _ = cookie.check();
        }
    }
}
