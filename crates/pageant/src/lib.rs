//! Talks to Pageant, the key agent of PuTTY, through a window message and shared
//! memory.
//!
//! russh depends on a crate of this name, which links `combase.dll`. Windows 7
//! does not have it, and programs that need it do not start there. This one offers
//! what russh uses and only calls functions that are older.
#![cfg(windows)]

use std::fmt;
use std::io::{self, ErrorKind};
use std::pin::Pin;
use std::ptr::null;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageW, WM_COPYDATA};

/// Both are fixed by Pageant.
const MAGIC: usize = 0x804E_50BA;
const LIMIT: usize = 8192;

#[derive(Debug)]
pub enum Error {
    NotFound,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("Pageant is not running"),
        }
    }
}

impl std::error::Error for Error {}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn window() -> Option<HWND> {
    let name = wide("Pageant");
    // SAFETY: both strings end with a zero and live longer than the call.
    let window = unsafe { FindWindowW(name.as_ptr(), name.as_ptr()) };
    (!window.is_null()).then_some(window)
}

/// Memory that Pageant can open by its name.
struct Shared {
    mapping: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl Shared {
    fn new(name: &str) -> io::Result<Self> {
        let name = wide(name);
        // SAFETY: the name is as above, and no file is behind the memory.
        let mapping =
            unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, null(), PAGE_READWRITE, 0, LIMIT as u32, name.as_ptr()) };
        if mapping.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the mapping was just created with this size.
        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, LIMIT) };
        // Closes the mapping again if this fails.
        let shared = Self { mapping, view };
        if shared.view.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(shared)
    }

    fn write(&mut self, bytes: &[u8]) {
        assert!(bytes.len() <= LIMIT);
        // SAFETY: the view has room for LIMIT bytes, and Pageant only uses it
        // while it handles a message.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.view.Value.cast(), bytes.len()) }
    }

    /// The message in it, with its length in front.
    fn message(&self) -> io::Result<Vec<u8>> {
        // SAFETY: as above.
        let all = unsafe { std::slice::from_raw_parts(self.view.Value.cast::<u8>(), LIMIT) };
        let length = length(all).filter(|length| *length <= LIMIT);
        Ok(all[..length.ok_or(ErrorKind::InvalidData)?].to_vec())
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: nothing uses either of them any more.
        unsafe {
            if !self.view.Value.is_null() {
                UnmapViewOfFile(self.view);
            }
            CloseHandle(self.mapping);
        }
    }
}

/// Of the first message, including the four bytes that say how long it is.
fn length(bytes: &[u8]) -> Option<usize> {
    let size = bytes.first_chunk().map(|size| u32::from_be_bytes(*size) as usize)?;
    size.checked_add(4)
}

/// Waits for the answer, as long as Pageant may need to ask the user.
fn ask(request: &[u8]) -> io::Result<Vec<u8>> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let window = window().ok_or(ErrorKind::NotConnected)?;
    let name = format!("PageantRequest-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let mut shared = Shared::new(&name)?;
    shared.write(request);
    let name = [name.as_bytes(), &[0]].concat();
    let data = COPYDATASTRUCT { dwData: MAGIC, cbData: name.len() as u32, lpData: name.as_ptr().cast_mut().cast() };
    // SAFETY: the message only borrows `data`, and is over when this returns.
    let done = unsafe { SendMessageW(window, WM_COPYDATA, 0, &raw const data as isize) };
    if done == 0 {
        return Err(ErrorKind::ConnectionRefused.into());
    }
    shared.message()
}

/// Looks like a connection: what is written are requests, what is read their answers.
pub struct PageantStream {
    request: Vec<u8>,
    answer: Vec<u8>,
}

impl PageantStream {
    // russh waits for it.
    #[allow(clippy::unused_async)]
    pub async fn new() -> Result<Self, Error> {
        window().map(|_| Self { request: Vec::new(), answer: Vec::new() }).ok_or(Error::NotFound)
    }
}

impl AsyncRead for PageantStream {
    fn poll_read(mut self: Pin<&mut Self>, _: &mut Context, buf: &mut ReadBuf) -> Poll<io::Result<()>> {
        // Answers are there as soon as a request is written, so an empty one
        // means that there was none: the end.
        let n = self.answer.len().min(buf.remaining());
        buf.put_slice(&self.answer[..n]);
        self.answer.drain(..n);
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for PageantStream {
    fn poll_write(mut self: Pin<&mut Self>, _: &mut Context, bytes: &[u8]) -> Poll<io::Result<usize>> {
        self.request.extend_from_slice(bytes);
        while let Some(length) = length(&self.request) {
            if length > LIMIT {
                return Poll::Ready(Err(ErrorKind::InvalidInput.into()));
            }
            if self.request.len() < length {
                break;
            }
            let request: Vec<u8> = self.request.drain(..length).collect();
            let answer = ask(&request)?;
            self.answer.extend(answer);
        }
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
