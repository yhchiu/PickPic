//! Puts files on the clipboard, the way Explorer does. The crate for the rest of the
//! clipboard could as well, but needs a function that Windows 7 lacks.

use super::last_error;
use anyhow::{ensure, Result};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, POINT};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_HDROP;
use windows_sys::Win32::UI::Shell::DROPFILES;

/// They stay there after the program has ended.
pub fn copy_files(files: &[PathBuf]) -> Result<()> {
    ensure!(!files.is_empty(), "there are no files to copy");
    let mut names: Vec<u16> = Vec::new();
    for file in files {
        names.extend(std::path::absolute(file)?.as_os_str().encode_wide().chain([0]));
    }
    // An empty name is the end.
    names.push(0);
    let memory = list(&names)?;
    // SAFETY: Windows owns the memory once it has taken it; until then it is ours to free.
    unsafe {
        let mut taken = false;
        let mut result = Err(last_error("cannot open the clipboard"));
        if OpenClipboard(null_mut()) != 0 {
            EmptyClipboard();
            taken = !SetClipboardData(CF_HDROP.into(), memory).is_null();
            result = if taken { Ok(()) } else { Err(last_error("cannot fill the clipboard")) };
            CloseClipboard();
        }
        if !taken {
            GlobalFree(memory);
        }
        result
    }
}

/// The names behind the header that Windows expects.
fn list(names: &[u16]) -> Result<HGLOBAL> {
    let start = size_of::<DROPFILES>();
    let header = DROPFILES { pFiles: start as u32, pt: POINT { x: 0, y: 0 }, fNC: 0, fWide: 1 };
    // SAFETY: there is room for the header and the names, and nobody else knows the
    // memory. The header has an even size, but need not be aligned.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, start + size_of_val(names));
        ensure!(!memory.is_null(), last_error("no memory for the clipboard"));
        let place = GlobalLock(memory).cast::<u8>();
        if place.is_null() {
            let error = last_error("no memory for the clipboard");
            GlobalFree(memory);
            return Err(error);
        }
        place.cast::<DROPFILES>().write_unaligned(header);
        std::ptr::copy_nonoverlapping(names.as_ptr().cast::<u8>(), place.add(start), size_of_val(names));
        GlobalUnlock(memory);
        Ok(memory)
    }
}
