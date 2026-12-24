//! Screens and windows that the user shares with us, for recording under Wayland.

use super::pipewire::{self, Stream};
use super::portal::{token, Answer, Options, Portal};
use anyhow::{anyhow, Context as _, Result};
use pickpic_core::{Rect, RgbaImage};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedFd, OwnedObjectPath, Value};

const MONITOR: u32 = 1;
const WINDOW: u32 = 2;

const POINTER_HIDDEN: u32 = 1;
const POINTER_VISIBLE: u32 = 2;

/// Until the user takes it back.
const PERSIST: u32 = 2;

/// One monitor or window, as long as it is shared.
pub struct Cast {
    // The first field is dropped first: pictures end before the permission does.
    stream: Stream,
    session: Session,
    window: bool,
    place: Option<Rect>,
}

/// What the portal allowed. Ends when it is dropped.
struct Session {
    bus: Connection,
    path: OwnedObjectPath,
    /// By the user, in the desktop.
    closed: Arc<AtomicBool>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let interface = Some("org.freedesktop.portal.Session");
        let service = Some("org.freedesktop.portal.Desktop");
        if let Err(e) = self.bus.call_method(service, &self.path, interface, "Close", &()) {
            log::debug!("the session was closed already: {e}");
        }
    }
}

/// The part of a stream's description that is of use.
#[derive(Debug, PartialEq)]
struct Source {
    node: u32,
    window: bool,
    place: Option<Rect>,
}

fn source(answer: &Answer) -> Result<Source> {
    let streams = answer.get("streams").context("the portal did not share anything")?.try_clone()?;
    let streams = <Vec<(u32, Answer)>>::try_from(streams).map_err(|e| anyhow!("unexpected answer: {e}"))?;
    let (node, details) = streams.into_iter().next().context("the portal did not share anything")?;
    let pair = |name: &str| <(i32, i32)>::try_from(details.get(name)?.try_clone().ok()?).ok();
    let place = pair("position").zip(pair("size")).map(|((x, y), (w, h))| Rect::new(x, y, w as u32, h as u32));
    let kind = details.get("source_type").and_then(|kind| kind.downcast_ref::<u32>().ok());
    Ok(Source { node, window: kind == Some(WINDOW), place })
}

impl Cast {
    /// Whether this is possible here, or what is missing.
    pub fn check() -> Result<()> {
        pipewire::check()
    }

    /// Lets the user choose what to share. With the token of an earlier choice, it is
    /// used again without a question, if the desktop agrees. Returns the token for the
    /// next time. `None` means that the user does not want to share anything.
    pub fn ask(pointer: bool, rate: u32, earlier: Option<&str>) -> Result<Option<(Self, Option<String>)>> {
        // Better now than after a choice that is of no use.
        pipewire::check()?;
        let portal = Portal::new("org.freedesktop.portal.ScreenCast")?;
        let version = portal.number("version").context("the desktop portal cannot share the screen")?;
        let kinds = portal.number("AvailableSourceTypes").unwrap_or(MONITOR);
        let pointers = portal.number("AvailableCursorModes").unwrap_or(0);

        let options = Options::from([("session_handle_token", token().into())]);
        let Some(answer) = portal.request("CreateSession", options, |options| (options,))? else { return Ok(None) };
        let path = answer.get("session_handle").context("the portal gave no session")?;
        let path = path.downcast_ref::<&str>().map_err(|e| anyhow!("unexpected answer: {e}"))?;
        let path = OwnedObjectPath::try_from(path.to_owned())?;
        let session = Session { bus: portal.bus.clone(), path, closed: Arc::default() };
        session.watch()?;

        let mut options = Options::from([("types", Value::from(kinds & (MONITOR | WINDOW)))]);
        let mode = if pointer { POINTER_VISIBLE } else { POINTER_HIDDEN };
        if pointers & mode != 0 {
            options.insert("cursor_mode", mode.into());
        }
        if version >= 4 {
            options.insert("persist_mode", PERSIST.into());
            if let Some(token) = earlier {
                options.insert("restore_token", token.into());
            }
        }
        let path = &session.path;
        if portal.request("SelectSources", options, |options| (path, options))?.is_none() {
            return Ok(None);
        }
        let Some(answer) = portal.request("Start", Options::new(), |options| (path, "", options))? else {
            return Ok(None);
        };
        let Source { node, window, place } = source(&answer)?;
        let token = answer.get("restore_token").and_then(|token| token.downcast_ref::<String>().ok());
        log::info!("shared: {} {node} at {place:?}", if window { "window" } else { "monitor" });

        let remote: OwnedFd = portal.call("OpenPipeWireRemote", &(path, Options::new()))?.body().deserialize()?;
        let stream = Stream::open(remote.into(), node, rate)?;
        stream.wait(Duration::from_secs(5))?;
        Ok(Some((Self { stream, session, window, place }, token)))
    }

    /// Otherwise it is a monitor.
    pub fn is_window(&self) -> bool {
        self.window
    }

    /// Of a monitor in the arrangement of the desktop, which counts in logical pixels.
    pub fn place(&self) -> Option<Rect> {
        self.place
    }

    /// In pixels. That of a window may change.
    pub fn size(&self) -> (u32, u32) {
        self.stream.size().unwrap_or_default()
    }

    /// Whether the user stopped sharing it, or closed the window.
    pub fn ended(&self) -> bool {
        self.session.closed.load(Ordering::Relaxed) || self.stream.ended()
    }

    /// Part of what is to be seen now. What lies outside of it is black.
    pub fn capture(&self, rect: Rect) -> Result<RgbaImage> {
        self.stream.capture(rect)
    }
}

impl Session {
    /// Learns when the desktop ends it. The thread ends with the connection.
    fn watch(&self) -> Result<()> {
        let rule = format!(
            "type='signal',interface='org.freedesktop.portal.Session',member='Closed',path='{}'",
            self.path.as_str()
        );
        let mut signals = MessageIterator::for_match_rule(rule.as_str(), &self.bus, Some(4))?;
        let closed = self.closed.clone();
        std::thread::spawn(move || {
            if signals.next().is_some() {
                log::debug!("the desktop stopped sharing");
                closed.store(true, Ordering::Relaxed);
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::OwnedValue;

    fn answer(details: Vec<(&str, Value)>) -> Answer {
        let details: std::collections::HashMap<&str, Value> = details.into_iter().collect();
        let streams = Value::from(vec![(57u32, details)]);
        Answer::from([("streams".to_owned(), OwnedValue::try_from(streams).unwrap())])
    }

    #[test]
    fn understands_what_is_shared() {
        let monitor = answer(vec![
            ("position", Value::from((1920, -5))),
            ("size", Value::from((1280, 720))),
            ("source_type", Value::from(1u32)),
        ]);
        let place = Some(Rect::new(1920, -5, 1280, 720));
        assert_eq!(source(&monitor).unwrap(), Source { node: 57, window: false, place });
        let window = answer(vec![("source_type", Value::from(2u32)), ("size", Value::from((300, 200)))]);
        assert_eq!(source(&window).unwrap(), Source { node: 57, window: true, place: None });
        // Before version 3 of the interface, there was nothing else to share.
        assert_eq!(source(&answer(vec![])).unwrap(), Source { node: 57, window: false, place: None });
        assert!(source(&Answer::new()).is_err());
    }
}
