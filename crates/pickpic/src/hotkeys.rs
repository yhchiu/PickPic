use crate::app::{Command, Proxy};
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use pickpic_core::config::Trigger;
use pickpic_core::i18n::t;
use std::collections::BTreeMap;

pub struct Hotkeys {
    manager: Option<GlobalHotKeyManager>,
    active: Vec<(HotKey, Trigger)>,
}

impl Hotkeys {
    /// Must run on the main thread: Windows delivers hotkeys to the thread that
    /// registered them.
    pub fn new(proxy: Proxy) -> Self {
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                let _ = proxy.send_event(Command::Hotkey(event.id));
            }
        }));
        let manager = GlobalHotKeyManager::new().map_err(|e| log::warn!("no global hotkeys: {e}")).ok();
        Self { manager, active: Vec::new() }
    }

    /// Makes Escape work everywhere while a job runs that may cover the screen.
    pub fn watch_escape(&mut self, on: bool) {
        let Some(manager) = &self.manager else { return };
        let result = if on { manager.register(escape()) } else { manager.unregister(escape()) };
        if let Err(e) = result {
            log::debug!("Escape: {e}");
        }
    }

    pub fn is_escape(&self, id: u32) -> bool {
        id == escape().id()
    }

    pub fn trigger(&self, id: u32) -> Option<Trigger> {
        self.active.iter().find(|(key, _)| key.id() == id).map(|(_, trigger)| trigger.clone())
    }

    /// Replaces all registrations; returns what is wrong with each that failed.
    pub fn apply(&mut self, wanted: Vec<(Trigger, &str)>) -> BTreeMap<Trigger, String> {
        let Some(manager) = &self.manager else {
            let reason = t("Global hotkeys are not available in this session", "此工作階段不支援全域快速鍵");
            return wanted.into_iter().map(|(trigger, _)| (trigger, reason.to_owned())).collect();
        };
        for (key, _) in self.active.drain(..) {
            let _ = manager.unregister(key);
        }
        let mut errors = BTreeMap::new();
        for (trigger, text) in wanted.into_iter().filter(|(_, text)| !text.trim().is_empty()) {
            let error = match text.trim().parse::<HotKey>() {
                Err(_) => t("Not a valid key combination", "無效的按鍵組合").to_owned(),
                Ok(key) if self.active.iter().any(|(k, _)| k.id() == key.id()) => {
                    t("Already used above", "與上方的快速鍵重複").to_owned()
                }
                Ok(key) => match manager.register(key) {
                    Ok(()) => {
                        self.active.push((key, trigger));
                        continue;
                    }
                    Err(e) => {
                        log::warn!("hotkey {text} was refused: {e}");
                        t("Taken by another program or the desktop", "已被其他程式或桌面環境占用").to_owned()
                    }
                },
            };
            errors.insert(trigger, error);
        }
        errors
    }
}

fn escape() -> HotKey {
    HotKey::new(None, Code::Escape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkeys_are_valid_and_distinct() {
        let settings = pickpic_core::config::Settings::default();
        let mut ids: Vec<u32> = settings.hotkeys.values().map(|k| k.parse::<HotKey>().unwrap().id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), settings.hotkeys.len());
        assert!("Ctrl+Shift+4".parse::<HotKey>().is_ok());
    }
}
