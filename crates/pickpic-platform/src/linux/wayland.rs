//! Screenshots under Wayland, where only the compositor can read the screen.

use anyhow::{anyhow, bail, ensure, Context as _, Result};
use pickpic_core::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

type Method = fn(bool) -> Result<RgbaImage>;

/// Tries each mechanism in turn; the error lists why all of them failed.
pub fn screenshot(cursor: bool) -> Result<RgbaImage> {
    let mut failures = Vec::new();
    let methods: [(&str, Method); 3] = [("GNOME Shell", gnome_shell), ("desktop portal", portal), ("grim", grim)];
    for (name, method) in methods {
        match method(cursor) {
            Ok(image) => return Ok(image),
            Err(e) => failures.push(format!("{name}: {e:#}")),
        }
    }
    bail!("the Wayland compositor did not provide a screenshot ({})", failures.join("; "))
}

/// GNOME up to version 40, including Debian 10, lets any program do this without
/// asking. Later versions refuse and the portal takes over.
fn gnome_shell(cursor: bool) -> Result<RgbaImage> {
    let file = temp_file();
    let target = file.0.to_str().context("the temporary directory is not valid UTF-8")?;
    let reply = Connection::session()?.call_method(
        Some("org.gnome.Shell.Screenshot"),
        "/org/gnome/Shell/Screenshot",
        Some("org.gnome.Shell.Screenshot"),
        "Screenshot",
        &(cursor, false, target),
    );
    // Before GNOME 3.38 the interface was only reachable under this name.
    let reply = match reply {
        Ok(reply) => reply,
        Err(_) => Connection::session()?.call_method(
            Some("org.gnome.Shell"),
            "/org/gnome/Shell/Screenshot",
            Some("org.gnome.Shell.Screenshot"),
            "Screenshot",
            &(cursor, false, target),
        )?,
    };
    let (ok, _): (bool, String) = reply.body().deserialize()?;
    ensure!(ok, "request failed");
    read(&file.0)
}

fn portal(_cursor: bool) -> Result<RgbaImage> {
    let bus = Connection::session()?;
    let token = format!("pickpic{}", pickpic_core::naming::random_chars(b"0123456789abcdef", 12));
    let sender = bus.unique_name().context("no bus name")?.trim_start_matches(':').replace('.', "_");
    let request = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    // Subscribe first: the answer may arrive before the call returns.
    let rule = format!("type='signal',interface='org.freedesktop.portal.Request',member='Response',path='{request}'");
    let mut answers = MessageIterator::for_match_rule(rule.as_str(), &bus, Some(4))?;
    let options = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("interactive", Value::from(false)),
        ("modal", Value::from(false)),
    ]);
    let reply = bus.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Screenshot"),
        "Screenshot",
        &("", options),
    )?;
    let actual: OwnedObjectPath = reply.body().deserialize()?;
    ensure!(actual.as_str() == request, "the portal is too old to track requests");
    let answer = answers.next().context("the portal went away")??;
    let (code, results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
    ensure!(code == 0, "the request was declined");
    let uri = results.get("uri").context("no file in the answer")?;
    let uri: &str = uri.downcast_ref().map_err(|e| anyhow!("{e}"))?;
    let path = file_from_uri(uri).context("the answer is not a local file")?;
    let image = read(&path);
    // The portal leaves the file behind for us to clean up.
    let _ = std::fs::remove_file(&path);
    image
}

/// For wlroots compositors such as Sway.
fn grim(cursor: bool) -> Result<RgbaImage> {
    let file = temp_file();
    let mut command = std::process::Command::new("grim");
    if cursor {
        command.arg("-c");
    }
    let output = command.arg(&file.0).output().context("cannot run it")?;
    ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    read(&file.0)
}

struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn temp_file() -> TempFile {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let name = pickpic_core::naming::random_chars(b"0123456789abcdef", 16);
    TempFile(dir.join(format!("pickpic-{name}.png")))
}

fn read(path: &Path) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    pickpic_core::output::decode(&bytes)
}

fn file_from_uri(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = uri.strip_prefix("file://")?.bytes();
    let mut path = Vec::new();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            path.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            path.push(b);
        }
    }
    Some(std::ffi::OsString::from_vec(path).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_file_uris() {
        assert_eq!(file_from_uri("file:///home/u/a%20b%E5%9C%96.png"), Some("/home/u/a b圖.png".into()));
        assert_eq!(file_from_uri("https://x.example/a.png"), None);
        assert_eq!(file_from_uri("file:///bad%2"), None);
    }
}
