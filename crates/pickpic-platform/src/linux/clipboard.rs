//! Puts files on the clipboard. Under Wayland, XWayland passes them on.
//!
//! File managers do not agree on how to say it, so it is said in several ways.

use anyhow::{ensure, Context as _, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        // Most programs, among them Dolphin, browsers and those for mail.
        URI_LIST: b"text/uri-list",
        // Thunar, Nemo, and Nautilus since version 43.
        GNOME: b"x-special/gnome-copied-files",
        // Caja.
        MATE: b"x-special/mate-copied-files",
        UTF8_STRING,
        UTF8_TEXT: b"text/plain;charset=utf-8",
        TEXT: b"text/plain",
    }
}

/// Offers them until something else is copied or the program ends.
pub fn copy_files(files: &[PathBuf]) -> Result<()> {
    ensure!(!files.is_empty(), "there are no files to copy");
    let files = files.iter().map(std::path::absolute).collect::<std::io::Result<Vec<_>>>()?;
    let (conn, screen) = x11rb::connect(None).context("cannot connect to the X server")?;
    let atoms = Atoms::new(&conn)?.reply()?;
    let window = conn.generate_id()?;
    let (root, nothing) = (conn.setup().roots[screen].root, CreateWindowAux::new());
    let class = WindowClass::COPY_FROM_PARENT;
    conn.create_window(COPY_DEPTH_FROM_PARENT, window, root, 0, 0, 1, 1, 0, class, COPY_FROM_PARENT, &nothing)?;
    conn.set_selection_owner(window, atoms.CLIPBOARD, CURRENT_TIME)?;
    let owner = conn.get_selection_owner(atoms.CLIPBOARD)?.reply()?.owner;
    ensure!(owner == window, "another program keeps the clipboard");
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let version = std::fs::read_to_string("/usr/share/gnome/gnome-version.xml").unwrap_or_default();
    let forms = forms(&atoms, &files, reads_text(&desktop, &version));
    std::thread::Builder::new().name("copied files".into()).spawn(move || {
        if let Err(e) = serve(&conn, &atoms, &forms) {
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

/// The files in every form, each with the type to ask for it.
fn forms(atoms: &Atoms, files: &[PathBuf], as_text: bool) -> Vec<(Atom, Vec<u8>)> {
    let addresses: Vec<String> = files.iter().map(|file| address(file)).collect();
    let copied = format!("copy\n{}", addresses.join("\n"));
    let text = if as_text {
        format!("x-special/nautilus-clipboard\n{copied}\n")
    } else {
        files.iter().map(|file| file.to_string_lossy()).collect::<Vec<_>>().join("\n")
    };
    let list: String = addresses.iter().map(|address| format!("{address}\r\n")).collect();
    vec![
        (atoms.URI_LIST, list.into()),
        (atoms.GNOME, copied.clone().into()),
        (atoms.MATE, copied.into()),
        (atoms.UTF8_TEXT, text.clone().into()),
        (atoms.UTF8_STRING, text.clone().into()),
        (atoms.TEXT, text.into()),
    ]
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

fn serve(conn: &RustConnection, atoms: &Atoms, forms: &[(Atom, Vec<u8>)]) -> Result<()> {
    loop {
        match conn.wait_for_event()? {
            // Something else was copied.
            Event::SelectionClear(event) if event.selection == atoms.CLIPBOARD => return Ok(()),
            Event::SelectionRequest(request) => {
                // Old programs name no property and expect it at the target.
                let place = if request.property == NONE { request.target } else { request.property };
                let form = forms.iter().find(|(kind, _)| *kind == request.target);
                let known = request.target == atoms.TARGETS || form.is_some();
                if let Some((kind, content)) = form {
                    conn.change_property8(PropMode::REPLACE, request.requestor, place, *kind, content)?;
                } else if known {
                    let kinds: Vec<Atom> =
                        [atoms.TARGETS].into_iter().chain(forms.iter().map(|(kind, _)| *kind)).collect();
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
        let atoms =
            Atoms { CLIPBOARD: 1, TARGETS: 2, URI_LIST: 3, GNOME: 4, MATE: 5, UTF8_STRING: 6, UTF8_TEXT: 7, TEXT: 8 };
        let files = ["/a b.png".into(), "/c.mp4".into()];
        let form = |forms: &[(Atom, Vec<u8>)], kind| {
            let found = forms.iter().find(|(own, _)| *own == kind).unwrap();
            String::from_utf8(found.1.clone()).unwrap()
        };
        let usual = forms(&atoms, &files, false);
        assert_eq!(form(&usual, 3), "file:///a%20b.png\r\nfile:///c.mp4\r\n");
        assert_eq!(form(&usual, 4), "copy\nfile:///a%20b.png\nfile:///c.mp4");
        assert_eq!(form(&usual, 6), "/a b.png\n/c.mp4");
        let old = forms(&atoms, &files, true);
        assert_eq!(form(&old, 7), "x-special/nautilus-clipboard\ncopy\nfile:///a%20b.png\nfile:///c.mp4\n");
        assert_eq!(form(&old, 3), form(&usual, 3));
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
