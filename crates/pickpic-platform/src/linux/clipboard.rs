//! Puts files on the clipboard. File managers do not agree on how to say it, so it is
//! said in several ways.
//!
//! Desktops with a protocol for clipboard programs, such as Sway and KDE, only listen
//! to X11 while a window of it is in front. GNOME lacks that protocol, but always
//! listens.

use super::session;
use crate::Session;
use anyhow::{ensure, Context as _, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

/// Most programs, among them Dolphin, browsers and those for mail.
const URI_LIST: &str = "text/uri-list";
/// Thunar, Nemo, and Nautilus since version 43.
const GNOME: &str = "x-special/gnome-copied-files";
/// Caja.
const MATE: &str = "x-special/mate-copied-files";
const TEXT: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

/// The type to ask for, and what one gets.
type Form = (&'static str, Vec<u8>);

/// Offers them until something else is copied or the program ends.
pub fn copy_files(files: &[PathBuf]) -> Result<()> {
    ensure!(!files.is_empty(), "there are no files to copy");
    let files = files.iter().map(std::path::absolute).collect::<std::io::Result<Vec<_>>>()?;
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let version = std::fs::read_to_string("/usr/share/gnome/gnome-version.xml").unwrap_or_default();
    let forms = forms(&files, reads_text(&desktop, &version));
    if session() == Session::Wayland {
        match offer_by_wayland(&forms) {
            Ok(()) => return Ok(()),
            Err(e) => log::debug!("the files are copied by X11: {e}"),
        }
    }
    offer_by_x11(forms)
}

fn offer_by_wayland(forms: &[Form]) -> Result<(), wl_clipboard_rs::copy::Error> {
    let source = |(kind, content): &Form| MimeSource {
        source: Source::Bytes(content.clone().into()),
        mime_type: MimeType::Specific((*kind).to_owned()),
    };
    let mut options = Options::new();
    options.omit_additional_text_mime_types(true);
    options.copy_multi(forms.iter().map(source).collect())
}

fn offer_by_x11(forms: Vec<Form>) -> Result<()> {
    let (conn, screen) = x11rb::connect(None).context("cannot connect to the X server")?;
    let atom = |name: &str| -> Result<Atom> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
    let (clipboard, targets) = (atom("CLIPBOARD")?, atom("TARGETS")?);
    let forms = forms.into_iter().map(|(kind, content)| Ok((atom(kind)?, content))).collect::<Result<Vec<_>>>()?;
    let window = conn.generate_id()?;
    let (root, nothing) = (conn.setup().roots[screen].root, CreateWindowAux::new());
    let class = WindowClass::COPY_FROM_PARENT;
    conn.create_window(COPY_DEPTH_FROM_PARENT, window, root, 0, 0, 1, 1, 0, class, COPY_FROM_PARENT, &nothing)?;
    conn.set_selection_owner(window, clipboard, CURRENT_TIME)?;
    let owner = conn.get_selection_owner(clipboard)?.reply()?.owner;
    ensure!(owner == window, "another program keeps the clipboard");
    std::thread::Builder::new().name("copied files".into()).spawn(move || {
        if let Err(e) = serve(&conn, clipboard, targets, &forms) {
            log::error!("cannot offer the copied files any more: {e:#}");
        }
    })?;
    Ok(())
}

/// Whether the file manager of the desktop only understands its own kind of text, as
/// Nautilus did from GNOME 3.30 to 3.38. Those are the versions in Debian 10 and 11.
fn reads_text(desktop: &str, version: &str) -> bool {
    let number = |name: &str| {
        let (_, rest) = version.split_once(&format!("<{name}>"))?;
        rest.split_once('<')?.0.trim().parse::<u32>().ok()
    };
    let gnome = desktop.split(':').any(|name| name.eq_ignore_ascii_case("GNOME"));
    gnome && number("platform") == Some(3) && number("minor").is_some_and(|minor| (30..=38).contains(&minor))
}

fn forms(files: &[PathBuf], as_text: bool) -> Vec<Form> {
    let addresses: Vec<String> = files.iter().map(|file| address(file)).collect();
    let copied = format!("copy\n{}", addresses.join("\n"));
    let text = if as_text {
        format!("x-special/nautilus-clipboard\n{copied}\n")
    } else {
        files.iter().map(|file| file.to_string_lossy()).collect::<Vec<_>>().join("\n")
    };
    let list: String = addresses.iter().map(|address| format!("{address}\r\n")).collect();
    let special = [(URI_LIST, list), (GNOME, copied.clone()), (MATE, copied)];
    let text = TEXT.map(|kind| (kind, text.clone()));
    special.into_iter().chain(text).map(|(kind, content)| (kind, content.into_bytes())).collect()
}

/// As a link. Everything that could mean something else is encoded.
fn address(file: &Path) -> String {
    let mut link = "file://".to_owned();
    for byte in file.as_os_str().as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => link.push(*byte as char),
            _ => link.push_str(&format!("%{byte:02X}")),
        }
    }
    link
}

fn serve(conn: &RustConnection, clipboard: Atom, targets: Atom, forms: &[(Atom, Vec<u8>)]) -> Result<()> {
    loop {
        match conn.wait_for_event()? {
            // Something else was copied.
            Event::SelectionClear(event) if event.selection == clipboard => return Ok(()),
            Event::SelectionRequest(request) => {
                // Old programs name no property and expect it at the target.
                let place = if request.property == NONE { request.target } else { request.property };
                let form = forms.iter().find(|(kind, _)| *kind == request.target);
                let known = request.target == targets || form.is_some();
                if let Some((kind, content)) = form {
                    conn.change_property8(PropMode::REPLACE, request.requestor, place, *kind, content)?;
                } else if known {
                    let kinds: Vec<Atom> = [targets].into_iter().chain(forms.iter().map(|(kind, _)| *kind)).collect();
                    conn.change_property32(PropMode::REPLACE, request.requestor, place, AtomEnum::ATOM, &kinds)?;
                }
                let answer = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: request.time,
                    requestor: request.requestor,
                    selection: request.selection,
                    target: request.target,
                    property: if known { place } else { NONE },
                };
                conn.send_event(false, request.requestor, EventMask::NO_EVENT, answer)?;
                conn.flush()?;
            }
            // Whoever asked may be gone already, which is no reason to stop.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_say_exactly_which_file() {
        let link = address(Path::new("/home/me/截圖 1#a%.png"));
        assert_eq!(link, "file:///home/me/%E6%88%AA%E5%9C%96%201%23a%25.png");
    }

    #[test]
    fn every_file_manager_finds_its_form() {
        let files = ["/a b.png".into(), "/c.mp4".into()];
        let form = |forms: &[Form], kind| {
            let found = forms.iter().find(|(own, _)| *own == kind).unwrap();
            String::from_utf8(found.1.clone()).unwrap()
        };
        let usual = forms(&files, false);
        assert_eq!(form(&usual, URI_LIST), "file:///a%20b.png\r\nfile:///c.mp4\r\n");
        assert_eq!(form(&usual, GNOME), "copy\nfile:///a%20b.png\nfile:///c.mp4");
        assert_eq!(form(&usual, "UTF8_STRING"), "/a b.png\n/c.mp4");
        let old = forms(&files, true);
        let expected = "x-special/nautilus-clipboard\ncopy\nfile:///a%20b.png\nfile:///c.mp4\n";
        assert_eq!(form(&old, "text/plain;charset=utf-8"), expected);
        assert_eq!(form(&old, URI_LIST), form(&usual, URI_LIST));
    }

    #[test]
    fn only_some_versions_of_gnome_read_text() {
        let version = |platform: u32, minor: u32| {
            format!("<?xml version=\"1.0\"?>\n<gnome-version>\n <platform>{platform}</platform>\n <minor>{minor}</minor>\n</gnome-version>")
        };
        assert!(reads_text("GNOME", &version(3, 30)));
        assert!(reads_text("ubuntu:GNOME", &version(3, 38)));
        assert!(!reads_text("GNOME", &version(3, 28)));
        assert!(!reads_text("GNOME", &version(43, 9)));
        // The files of GNOME may be there without its file manager being in use.
        assert!(!reads_text("XFCE", &version(3, 30)));
        assert!(!reads_text("GNOME", ""));
    }
}
