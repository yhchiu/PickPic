//! Printers of Windows. What is chosen for a job is kept in a DEVMODE, to which drivers
//! add things that only they understand; here it is just bytes.

use super::{from_wide, last_error, wide};
use crate::{Paper, PrintJob};
use anyhow::{ensure, Context as _, Result};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::Printing::*;
use windows_sys::Win32::Storage::Xps::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};

/// Memory for structures that need to be aligned.
fn room(bytes: usize) -> Vec<u64> {
    vec![0; bytes.div_ceil(8)]
}

pub fn printers() -> Result<(Vec<String>, Option<String>)> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut needed, mut count) = (0, 0);
    let mut buffer = Vec::new();
    // The list may become longer in between.
    for _ in 0..5 {
        buffer = room(needed as usize);
        let size = (buffer.len() * 8) as u32;
        // SAFETY: the buffer has the size that is given.
        let ok =
            unsafe { EnumPrintersW(flags, null(), 4, buffer.as_mut_ptr().cast(), size, &mut needed, &mut count) != 0 };
        if ok {
            break;
        }
        // SAFETY: no preconditions.
        ensure!(unsafe { GetLastError() } == ERROR_INSUFFICIENT_BUFFER, last_error("cannot list the printers"));
        count = 0;
    }
    // SAFETY: that many entries were written, and they point to text in the same buffer.
    let names = unsafe {
        let entries = std::slice::from_raw_parts(buffer.as_ptr().cast::<PRINTER_INFO_4W>(), count as usize);
        entries.iter().map(|entry| text(entry.pPrinterName)).collect()
    };
    let mut name = [0u16; 512];
    let mut length = name.len() as u32;
    // SAFETY: the buffer has the length that is given.
    let known = unsafe { GetDefaultPrinterW(name.as_mut_ptr(), &mut length) != 0 };
    Ok((names, known.then(|| from_wide(&name))))
}

/// # Safety
/// It must be null or point to text that ends with a zero.
unsafe fn text(start: *const u16) -> String {
    if start.is_null() {
        return String::new();
    }
    let length = (0..).take_while(|i| unsafe { *start.add(*i) } != 0).count();
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(start, length) })
}

struct Printer {
    name: Vec<u16>,
    handle: PRINTER_HANDLE,
}

impl Drop for Printer {
    fn drop(&mut self) {
        // SAFETY: it was opened by us.
        unsafe { ClosePrinter(self.handle) };
    }
}

impl Printer {
    fn open(name: &str) -> Result<Self> {
        let (wide, mut handle) = (wide(name), PRINTER_HANDLE::default());
        // SAFETY: the name ends with a zero.
        let ok = unsafe { OpenPrinterW(wide.as_ptr(), &mut handle, null()) != 0 };
        ensure!(ok, last_error(&format!("cannot open the printer {name}")));
        Ok(Self { name: wide, handle })
    }

    /// Lets the driver complete or check settings, or the user change them. Nothing if
    /// the user does not want to.
    fn settings(&self, from: Option<&[u64]>, ask: bool) -> Result<Option<Vec<u64>>> {
        let input = from.map_or(null(), |from| from.as_ptr().cast::<DEVMODEW>());
        // SAFETY: the name ends with a zero, and the driver tells how much room it needs.
        unsafe {
            let size = DocumentPropertiesW(null_mut(), self.handle, self.name.as_ptr(), null_mut(), null(), 0);
            ensure!(size > 0, last_error("the printer does not tell its settings"));
            let mut buffer = room((size as usize).max(size_of::<DEVMODEW>()));
            let mut mode = DM_OUT_BUFFER;
            if !input.is_null() {
                mode |= DM_IN_BUFFER;
            }
            if ask {
                mode |= DM_IN_PROMPT;
            }
            let output = buffer.as_mut_ptr().cast::<DEVMODEW>();
            match DocumentPropertiesW(null_mut(), self.handle, self.name.as_ptr(), output, input, mode as u32) {
                IDOK => Ok(Some(buffer)),
                IDCANCEL => Ok(None),
                _ => Err(last_error("the printer does not accept these settings")),
            }
        }
    }

    /// Those that were made before for this printer, or else its defaults.
    fn begin(&self, own: &[u8]) -> Result<Vec<u64>> {
        if own.len() < size_of::<DEVMODEW>() {
            return self.settings(None, false)?.context("the printer has no settings");
        }
        let mut buffer = room(own.len());
        // SAFETY: there is room for all of them.
        unsafe { std::ptr::copy_nonoverlapping(own.as_ptr(), buffer.as_mut_ptr().cast(), own.len()) };
        Ok(buffer)
    }

    /// How many entries there are of what the driver knows.
    ///
    /// # Safety
    /// There must be room for all of them.
    unsafe fn ask(&self, what: PRINTER_DEVICE_CAPABILITIES, into: *mut u16) -> usize {
        unsafe { DeviceCapabilitiesW(self.name.as_ptr(), null(), what, into, null()) }.max(0) as usize
    }
}

fn mode(settings: &mut [u64]) -> &mut DEVMODEW {
    // SAFETY: all of them come from `Printer::settings` and are at least that large.
    unsafe { &mut *settings.as_mut_ptr().cast() }
}

pub fn papers(printer: &str, own: &[u8]) -> Result<(Vec<Paper>, Option<usize>)> {
    let printer = Printer::open(printer)?;
    const NAME: usize = 64;
    // SAFETY: there is room for as many entries as the driver has.
    let (ids, names, sizes) = unsafe {
        let count = printer.ask(DC_PAPERS, null_mut());
        let count = count.min(printer.ask(DC_PAPERNAMES, null_mut())).min(printer.ask(DC_PAPERSIZE, null_mut()));
        // A driver that finds one more in the meantime should not do any harm.
        let (mut ids, mut names) = (vec![0u16; 2 * count + 64], vec![0u16; (2 * count + 64) * NAME]);
        let mut sizes = vec![POINT::default(); 2 * count + 64];
        printer.ask(DC_PAPERS, ids.as_mut_ptr());
        printer.ask(DC_PAPERNAMES, names.as_mut_ptr());
        printer.ask(DC_PAPERSIZE, sizes.as_mut_ptr().cast());
        ids.truncate(count);
        (ids, names, sizes)
    };
    let papers: Vec<Paper> = ids
        .iter()
        .zip(names.chunks(NAME).zip(&sizes))
        .filter(|(_, (_, size))| size.x > 0 && size.y > 0)
        .map(|(id, (name, size))| Paper {
            id: id.to_string(),
            name: from_wide(name),
            size: (size.x as f32 / 10.0, size.y as f32 / 10.0),
        })
        .collect();
    ensure!(!papers.is_empty(), "the printer does not tell which paper it takes");
    let mut settings = printer.begin(own)?;
    // SAFETY: every variant consists of plain numbers.
    let chosen = unsafe { mode(&mut settings).Anonymous1.Anonymous1.dmPaperSize } as u16;
    let default = papers.iter().position(|paper| paper.id == chosen.to_string());
    Ok((papers, default))
}

/// The dialog of the driver; nothing if it was cancelled.
pub fn printer_settings(printer: &str, own: &[u8]) -> Result<Option<Vec<u8>>> {
    let printer = Printer::open(printer)?;
    let before = printer.begin(own)?;
    let after = printer.settings(Some(&before), true)?;
    Ok(after.map(|settings| settings.iter().flat_map(|part| part.to_ne_bytes()).collect()))
}

/// A page to draw on; released on drop.
struct Canvas(HDC);

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: it was created by us.
        unsafe { DeleteDC(self.0) };
    }
}

/// Returns whether it was not cancelled: printers that write files ask for a name.
pub fn print(job: &PrintJob) -> Result<bool> {
    let printer = Printer::open(job.printer)?;
    let mut settings = printer.begin(job.own)?;
    // SAFETY: the driver tells a number.
    let most = unsafe { printer.ask(DC_COPIES, null_mut()) };
    // Not every driver can make copies.
    let (by_driver, by_us) = if most >= job.copies as usize { (job.copies, 1) } else { (1, job.copies) };
    let chosen = mode(&mut settings);
    chosen.dmFields &= !(DM_PAPERLENGTH | DM_PAPERWIDTH | DM_FORMNAME);
    chosen.dmFields |= DM_ORIENTATION | DM_PAPERSIZE | DM_COPIES;
    // SAFETY: every variant consists of plain numbers.
    let page = unsafe { &mut chosen.Anonymous1.Anonymous1 };
    page.dmOrientation = if job.layout.turned { DMORIENT_LANDSCAPE } else { DMORIENT_PORTRAIT } as i16;
    page.dmPaperSize = job.paper.id.parse::<u16>().context("unknown paper")? as i16;
    page.dmCopies = by_driver as i16;
    let settings = printer.settings(Some(&settings), false)?.context("the printer has no settings")?;

    let title = wide(job.title);
    // SAFETY: all pointers stay valid during the calls, and the canvas is released at the end.
    unsafe {
        let canvas = CreateDCW(wide("WINSPOOL").as_ptr(), printer.name.as_ptr(), null(), settings.as_ptr().cast());
        ensure!(!canvas.is_null(), last_error("cannot draw for the printer"));
        let canvas = Canvas(canvas);
        let document = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: title.as_ptr(),
            lpszOutput: null(),
            lpszDatatype: null(),
            fwType: 0,
        };
        if StartDocW(canvas.0, &document) <= 0 {
            return match GetLastError() {
                ERROR_CANCELLED | ERROR_PRINT_CANCELLED => Ok(false),
                _ => Err(last_error("cannot begin to print")),
            };
        }
        for _ in 0..by_us {
            for (part, place) in &job.layout.parts {
                if let Err(e) = draw(&canvas, job, part, place) {
                    AbortDoc(canvas.0);
                    return Err(e);
                }
            }
        }
        ensure!(EndDoc(canvas.0) > 0, last_error("cannot finish printing"));
    }
    Ok(true)
}

/// One page.
///
/// # Safety
/// A document must have been started.
unsafe fn draw(
    canvas: &Canvas,
    job: &PrintJob,
    part: &pickpic_core::Rect,
    place: &pickpic_core::print::Place,
) -> Result<()> {
    let piece = pickpic_core::output::crop(job.image, part.x as u32, part.y as u32, part.w, part.h);
    // Blue comes first, and paper is white where nothing is.
    let mut pixels = piece.into_raw();
    for p in pixels.as_chunks_mut::<4>().0 {
        let below = 255 - p[3] as u32;
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| ((c as u32 * p[3] as u32 + 255 * below + 127) / 255) as u8);
        *p = [b, g, r, 0];
    }
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (part.w as i32, -(part.h as i32));
    (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount, info.bmiHeader.biCompression) = (1, 32, BI_RGB);
    unsafe {
        ensure!(StartPage(canvas.0) > 0, last_error("cannot begin a page"));
        // The canvas begins where the printer can print, not at the edge of the paper.
        let across = |mm: f32| mm / 25.4 * GetDeviceCaps(canvas.0, LOGPIXELSX as i32) as f32;
        let down = |mm: f32| mm / 25.4 * GetDeviceCaps(canvas.0, LOGPIXELSY as i32) as f32;
        let x = across(place.x).round() as i32 - GetDeviceCaps(canvas.0, PHYSICALOFFSETX as i32);
        let y = down(place.y).round() as i32 - GetDeviceCaps(canvas.0, PHYSICALOFFSETY as i32);
        let (w, h) = (across(place.w).round().max(1.0) as i32, down(place.h).round().max(1.0) as i32);
        SetStretchBltMode(canvas.0, HALFTONE);
        SetBrushOrgEx(canvas.0, 0, 0, null_mut());
        let (from_w, from_h) = (part.w as i32, part.h as i32);
        let bits = pixels.as_ptr().cast();
        let rows = StretchDIBits(canvas.0, x, y, w, h, 0, 0, from_w, from_h, bits, &info, DIB_RGB_COLORS, SRCCOPY);
        ensure!(rows != 0 && rows != GDI_ERROR, last_error("the printer does not take the picture"));
        ensure!(EndPage(canvas.0) > 0, last_error("cannot finish a page"));
    }
    Ok(())
}
