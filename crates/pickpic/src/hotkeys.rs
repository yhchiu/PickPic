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

    /// Makes the registrations match; returns what is wrong with each that
    /// failed. Those that stay are left alone: replacing one takes a tenth of a
    /// second on X11, and a key pressed meanwhile would be lost.
    pub fn apply(&mut self, wanted: Vec<(Trigger, &str)>) -> BTreeMap<Trigger, String> {
        let Some(manager) = &self.manager else {
            let reason = t("Global hotkeys are not available in this session", "此工作階段不支援全域快速鍵");
            return wanted.into_iter().map(|(trigger, _)| (trigger, reason.to_owned())).collect();
        };
        let (keys, mut errors) = read(wanted);
        let is_wanted = |key: &HotKey| keys.iter().any(|(k, _)| k.id() == key.id());
        let (kept, gone): (Vec<_>, Vec<_>) = self.active.drain(..).map(|(key, _)| key).partition(is_wanted);
        for key in gone {
            let _ = manager.unregister(key);
        }
        for (key, trigger) in keys {
            if !kept.iter().any(|k| k.id() == key.id()) {
                if let Err(e) = manager.register(key) {
                    log::warn!("hotkey {key} was refused: {e}");
                    let reason = t("Taken by another program or the desktop", "已被其他程式或桌面環境占用");
                    errors.insert(trigger, reason.to_owned());
                    continue;
                }
                log::debug!("registered hotkey {key}");
            }
            self.active.push((key, trigger));
        }
        errors
    }
}

/// The usable keys, each only once, and what is wrong with the others.
fn read(wanted: Vec<(Trigger, &str)>) -> (Vec<(HotKey, Trigger)>, BTreeMap<Trigger, String>) {
    let mut keys: Vec<(HotKey, Trigger)> = Vec::new();
    let mut errors = BTreeMap::new();
    for (trigger, text) in wanted.into_iter().filter(|(_, text)| !text.trim().is_empty()) {
        match text.trim().parse::<HotKey>() {
            Err(_) => {
                errors.insert(trigger, t("Not a valid key combination", "無效的按鍵組合").to_owned());
            }
            Ok(key) if keys.iter().any(|(k, _)| k.id() == key.id()) => {
                errors.insert(trigger, t("Already used by another entry", "與其他快速鍵重複").to_owned());
            }
            Ok(key) => keys.push((key, trigger)),
        }
    }
    (keys, errors)
}

fn escape() -> HotKey {
    HotKey::new(None, Code::Escape)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pickpic_core::config::Action;

    #[test]
    fn invalid_and_repeated_keys_are_reported() {
        let workflow = |name: &str| Trigger::Workflow(name.into());
        let list = vec![
            (Trigger::Action(Action::Region), "Ctrl+Shift+4"),
            (workflow("same"), " ctrl+shift+4 "),
            (workflow("bad"), "Ctrl+Nonsense"),
            (workflow("none"), " "),
            (workflow("good"), "F9"),
        ];
        let (keys, errors) = read(list);
        let triggers: Vec<_> = keys.into_iter().map(|(_, trigger)| trigger).collect();
        assert_eq!(triggers, [Trigger::Action(Action::Region), workflow("good")]);
        assert_eq!(errors.into_keys().collect::<Vec<_>>(), [workflow("bad"), workflow("same")]);
    }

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
