//! Windows 7 and later. Every function imported here exists on Windows 7;
//! `tools/check_win7_imports.py` verifies that for the finished executable.

mod clipboard;
mod print;
mod sound;
mod vault;

use crate::{Monitor, Session, WindowInfo};
use anyhow::{anyhow, ensure, Context as _, Result};
use pickpic_core::config::UserDirs;
use pickpic_core::{Rect, RgbaImage};
use std::ffi::c_void;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::FromRawHandle;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::core::{BOOL, GUID, HRESULT};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Pictures, FOLDERID_RoamingAppData, SHGetKnownFolderPath,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub use clipboard::copy_files;
pub use print::{papers, print, printer_settings, printers};
pub use sound::Sound;
pub use vault::Vault;

pub fn session() -> Session {
    Session::Windows
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn from_wide(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

fn last_error(what: &str) -> anyhow::Error {
    anyhow!("{what}: {}", std::io::Error::last_os_error())
}

fn from_native(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, (r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32)
}

/// GDI needs no connection, so this holds nothing.
pub struct Screen(());

/// A 32-bit bitmap selected into a memory DC; released on drop.
struct Canvas {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Canvas {
    fn new(width: u32, height: u32) -> Result<Self> {
        unsafe {
            let screen = GetDC(null_mut());
            ensure!(!screen.is_null(), last_error("cannot access the screen"));
            let mut canvas = Canvas {
                screen,
                memory: CreateCompatibleDC(screen),
                bitmap: null_mut(),
                previous: null_mut(),
                bits: null_mut(),
                len: width as usize * height as usize * 4,
            };
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width as i32;
            info.bmiHeader.biHeight = -(height as i32); // Negative: top row first.
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = null_mut();
            canvas.bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            ensure!(
                !canvas.memory.is_null() && !canvas.bitmap.is_null() && !bits.is_null(),
                last_error("cannot allocate the capture bitmap")
            );
            canvas.bits = bits.cast();
            canvas.previous = SelectObject(canvas.memory, canvas.bitmap as HGDIOBJ);
            Ok(canvas)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.memory, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap as HGDIOBJ);
            }
            if !self.memory.is_null() {
                DeleteDC(self.memory);
            }
            ReleaseDC(null_mut(), self.screen);
        }
    }
}

impl Screen {
    pub fn open() -> Result<Self> {
        Ok(Self(()))
    }

    pub fn monitors(&self) -> Vec<Monitor> {
        unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
            let out = &mut *(out as *mut Vec<Monitor>);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                let primary = info.dwFlags & MONITORINFOF_PRIMARY != 0;
                out.push(Monitor { rect: from_native(&info.rcMonitor), primary });
            }
            TRUE
        }
        let mut monitors: Vec<Monitor> = Vec::new();
        unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), &mut monitors as *mut _ as LPARAM) };
        monitors
    }

    pub(crate) fn capture_all(&self, cursor: bool) -> Result<(Rect, RgbaImage, Vec<Monitor>)> {
        let monitors = self.monitors();
        let area = monitors.iter().fold(Rect::default(), |all, m| all.union(&m.rect));
        ensure!(!area.is_empty(), "no monitor is connected");
        Ok((area, self.capture(area, cursor)?, monitors))
    }

    pub fn capture(&self, rect: Rect, cursor: bool) -> Result<RgbaImage> {
        ensure!(!rect.is_empty(), "the region is empty");
        let canvas = Canvas::new(rect.w, rect.h)?;
        unsafe {
            // Without desktop composition (classic theme), translucent windows
            // are missing unless CAPTUREBLT is given. With it they are always
            // included, and the flag would only make the pointer flicker.
            let mut composed = FALSE;
            DwmIsCompositionEnabled(&mut composed);
            let mode = if composed == FALSE { SRCCOPY | CAPTUREBLT } else { SRCCOPY };
            let done = BitBlt(canvas.memory, 0, 0, rect.w as i32, rect.h as i32, canvas.screen, rect.x, rect.y, mode);
            ensure!(done != 0, last_error("cannot copy the screen"));
            if cursor {
                draw_cursor(canvas.memory, rect);
            }
            GdiFlush();
            let mut data = std::slice::from_raw_parts(canvas.bits, canvas.len).to_vec();
            for p in data.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
            RgbaImage::from_raw(rect.w, rect.h, data).context("capture size mismatch")
        }
    }

    pub fn windows(&self) -> Vec<WindowInfo> {
        unsafe extern "system" fn add(window: HWND, out: LPARAM) -> BOOL {
            let out = &mut *(out as *mut Vec<WindowInfo>);
            out.extend(describe(window));
            TRUE
        }
        let mut windows: Vec<WindowInfo> = Vec::new();
        // Enumeration follows the Z order from the top.
        unsafe { EnumWindows(Some(add), &mut windows as *mut _ as LPARAM) };
        windows
    }

    pub fn active_window(&self) -> Option<WindowInfo> {
        unsafe { describe(GetForegroundWindow()) }
    }

    pub fn cursor(&self) -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
    }

    /// Points the mouse wheel at whatever is at this place. Before Windows 10
    /// the wheel belongs to the active window, not to the one under the pointer.
    pub fn aim(&self, at: (i32, i32)) -> Result<()> {
        unsafe {
            SetCursorPos(at.0, at.1);
            let window = GetAncestor(WindowFromPoint(POINT { x: at.0, y: at.1 }), GA_ROOT);
            if !window.is_null() && window != GetForegroundWindow() {
                SetForegroundWindow(window);
            }
        }
        Ok(())
    }

    /// Turns the mouse wheel; positive is down.
    pub fn scroll(&self, notches: i32) -> Result<()> {
        unsafe {
            let mut input: INPUT = std::mem::zeroed();
            input.r#type = INPUT_MOUSE;
            input.Anonymous.mi.dwFlags = MOUSEEVENTF_WHEEL;
            input.Anonymous.mi.mouseData = (-120 * notches) as _;
            let sent = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
            ensure!(sent == 1, last_error("cannot scroll the window"));
        }
        Ok(())
    }

    /// Our windows are ordinary ones here; the caller only needs them in front.
    pub fn take_focus(&self, window: u64) -> Option<u64> {
        unsafe {
            let previous = GetForegroundWindow();
            SetForegroundWindow(window as usize as HWND);
            (!previous.is_null()).then_some(previous as usize as u64)
        }
    }

    pub fn restore_focus(&self, previous: u64) {
        unsafe { SetForegroundWindow(previous as usize as HWND) };
    }
}

unsafe fn draw_cursor(target: HDC, area: Rect) {
    let mut cursor: CURSORINFO = std::mem::zeroed();
    cursor.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
    if GetCursorInfo(&mut cursor) == 0 || cursor.flags & CURSOR_SHOWING == 0 {
        return;
    }
    let mut icon: ICONINFO = std::mem::zeroed();
    if GetIconInfo(cursor.hCursor, &mut icon) == 0 {
        return;
    }
    let x = cursor.ptScreenPos.x - icon.xHotspot as i32 - area.x;
    let y = cursor.ptScreenPos.y - icon.yHotspot as i32 - area.y;
    DrawIconEx(target, x, y, cursor.hCursor, 0, 0, 0, null_mut(), DI_NORMAL);
    // GetIconInfo hands over copies of both bitmaps.
    DeleteObject(icon.hbmMask as HGDIOBJ);
    if !icon.hbmColor.is_null() {
        DeleteObject(icon.hbmColor as HGDIOBJ);
    }
}

unsafe fn describe(window: HWND) -> Option<WindowInfo> {
    if window.is_null() || IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
        return None;
    }
    // Windows 8 and later keep suspended apps "visible" but cloaked. Windows 7
    // does not know the attribute and leaves the value at zero.
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4);
    if cloaked != 0 {
        return None;
    }
    let mut frame: RECT = std::mem::zeroed();
    let size = std::mem::size_of::<RECT>() as u32;
    let exact =
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&mut frame as *mut RECT).cast(), size);
    if exact < 0 && GetWindowRect(window, &mut frame) == 0 {
        return None;
    }
    let rect = from_native(&frame);
    if rect.w < 4 || rect.h < 4 {
        return None;
    }
    let mut title = [0u16; 512];
    GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    Some(WindowInfo { title: from_wide(&title), process: process_name(pid).unwrap_or_default(), rect })
}

unsafe fn process_name(pid: u32) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if process.is_null() {
        return None;
    }
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut len);
    CloseHandle(process);
    let path = (found != 0).then(|| from_wide(&path[..len as usize]))?;
    let name = path.rsplit('\\').next().unwrap_or(&path);
    Some(name.strip_suffix(".exe").unwrap_or(name).to_owned())
}

pub fn locale() -> String {
    let mut name = [0u16; 85];
    unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    from_wide(&name)
}

/// Lets a command line run from a console print there: the program is built for
/// the GUI subsystem and starts without one.
pub fn attach_console() {
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

// windows-sys links the first of these from combase.dll, which Windows 7 does not
// have. That import wins as soon as the feature Win32_System_Com is enabled, even
// over this declaration, so all functions of COM are declared here.
#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(memory: *const c_void);
    fn CoInitializeEx(reserved: *const c_void, mode: u32) -> HRESULT;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const GUID,
        outer: *mut c_void,
        context: u32,
        interface: *const GUID,
        object: *mut *mut c_void,
    ) -> HRESULT;
}

pub fn user_dirs() -> UserDirs {
    let known = |id: &GUID| unsafe {
        let mut text = null_mut();
        let result = SHGetKnownFolderPath(id, 0, null_mut(), &mut text);
        let path = (result >= 0 && !text.is_null()).then(|| {
            let len = (0..).take_while(|i| *text.add(*i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, len)))
        });
        CoTaskMemFree(text.cast());
        path
    };
    UserDirs {
        config: known(&FOLDERID_RoamingAppData),
        data: known(&FOLDERID_LocalAppData),
        pictures: known(&FOLDERID_Pictures),
    }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn autostart() -> bool {
    let (key, name) = (wide(RUN_KEY), wide("PickPic"));
    let (kind, data, size) = (null_mut(), null_mut(), null_mut());
    let status =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, kind, data, size) };
    status == ERROR_SUCCESS
}

pub fn set_autostart(enabled: bool) -> Result<()> {
    let key_path = wide(RUN_KEY);
    let name = wide("PickPic");
    unsafe {
        let mut key: HKEY = null_mut();
        let opened = RegOpenKeyExW(HKEY_CURRENT_USER, key_path.as_ptr(), 0, KEY_SET_VALUE, &mut key);
        ensure!(opened == ERROR_SUCCESS, "cannot open the startup key (error {opened})");
        let status = if enabled {
            let command = wide(&format!("\"{}\" --hidden", std::env::current_exe()?.display()));
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, command.as_ptr().cast(), command.len() as u32 * 2)
        } else {
            match RegDeleteValueW(key, name.as_ptr()) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                other => other,
            }
        };
        RegCloseKey(key);
        ensure!(status == ERROR_SUCCESS, "cannot change the startup entry (error {status})");
    }
    Ok(())
}

/// Popups can always be placed on Windows, so this is never needed.
pub fn notify(_title: &str, _body: &str) -> Result<()> {
    Ok(())
}

fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!("\\\\.\\pipe\\pickpic-{}", pickpic_core::naming::sanitize(&user))
}

/// Hands a message to the running instance. `false` means there is none.
pub fn ipc_send(message: &str) -> Result<bool> {
    // The pipe is briefly missing or busy while the server turns to the next
    // client.
    for _ in 0..20 {
        match std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            Ok(mut pipe) => {
                pipe.write_all(message.as_bytes())?;
                return Ok(true);
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e).context("cannot reach the running instance"),
        }
    }
    Err(anyhow!("the running instance does not respond"))
}

/// Receives messages from later instances on a background thread.
pub fn ipc_listen(handler: impl Fn(String) + Send + 'static) -> Result<()> {
    let name = wide(&pipe_name());
    // The default security descriptor lets only this user, administrators and
    // the system write to the pipe.
    let create = move |first: bool| unsafe {
        let open = PIPE_ACCESS_INBOUND | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let pipe = CreateNamedPipeW(name.as_ptr(), open, mode, 2, 0, 64 * 1024, 0, null());
        if pipe == INVALID_HANDLE_VALUE {
            Err(last_error("cannot create the control pipe"))
        } else {
            Ok(std::fs::File::from_raw_handle(pipe as _))
        }
    };
    let mut pipe = create(true)?;
    std::thread::Builder::new().name("ipc".into()).spawn(move || loop {
        use std::os::windows::io::AsRawHandle;
        let connected = unsafe { ConnectNamedPipe(pipe.as_raw_handle() as HANDLE, null_mut()) } != 0
            || std::io::Error::last_os_error().raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32);
        // Create the next instance first so the name never disappears.
        let next = create(false);
        if connected {
            let mut message = Vec::new();
            // Reading ends with an error when the client closes its side.
            let _ = (&mut pipe).take(64 * 1024).read_to_end(&mut message);
            if let Ok(message) = String::from_utf8(message) {
                handler(message);
            }
        }
        match next {
            Ok(next) => pipe = next,
            Err(e) => {
                log::error!("{e:#}");
                return;
            }
        }
    })?;
    Ok(())
}

/// A shared screen. Only Wayland has them: here, programs may simply look.
pub enum Cast {}

impl Cast {
    pub fn check() -> Result<()> {
        anyhow::bail!("the screen is not shared on Windows")
    }

    pub fn ask(_pointer: bool, _rate: u32, _earlier: Option<&str>) -> Result<Option<(Self, Option<String>)>> {
        Self::check().map(|()| None)
    }

    pub fn is_window(&self) -> bool {
        match *self {}
    }

    pub fn place(&self) -> Option<Rect> {
        match *self {}
    }

    pub fn size(&self) -> (u32, u32) {
        match *self {}
    }

    pub fn ended(&self) -> bool {
        match *self {}
    }

    pub fn capture(&self, _rect: Rect) -> Result<RgbaImage> {
        match *self {}
    }
}
