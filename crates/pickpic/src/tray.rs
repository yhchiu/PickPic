//! The notification area icon and its menu.

use crate::app::{Command, Proxy};
use pickpic_core::config::Action;
use pickpic_core::i18n::t;

/// Menu entries in order, each with the message it stands for; `None` is a
/// separator.
fn entries(workflows: &[String]) -> Vec<Option<(String, String)>> {
    let entry = |id: &str, label: &str| Some((id.to_owned(), label.to_owned()));
    let mut list: Vec<_> = Action::starting().map(|a| entry(a.id(), a.label())).collect();
    for action in [Action::AutoCapture, Action::UploadClipboard] {
        list.push(entry(action.id(), action.label()));
    }
    list.push(None);
    if !workflows.is_empty() {
        list.extend(workflows.iter().map(|name| entry(&format!("workflow\n{name}"), name)));
        list.push(None);
    }
    list.push(entry("folder", t("Open screenshots folder", "開啟截圖資料夾")));
    list.push(entry("show", t("Open PickPic", "開啟 PickPic")));
    list.push(None);
    list.push(entry("quit", t("Quit", "結束")));
    list
}

fn choose(proxy: &Proxy, message: &str) {
    if let Some(command) = Command::from_message(message) {
        let _ = proxy.send_event(command);
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::StandardItem;
    use ksni::MenuItem;

    struct Item {
        proxy: Proxy,
        workflows: Vec<String>,
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "pickpic".into()
        }

        fn title(&self) -> String {
            "PickPic".into()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            [22, 44]
                .into_iter()
                .map(|size| {
                    let argb = crate::icon::draw(size).pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
                    ksni::Icon { width: size as i32, height: size as i32, data: argb }
                })
                .collect()
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            choose(&self.proxy, "show");
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let item = |entry: Option<(String, String)>| match entry {
                None => MenuItem::Separator,
                Some((message, label)) => StandardItem {
                    // An underscore would mark the next letter as a shortcut.
                    label: label.replace('_', "__"),
                    activate: Box::new(move |tray: &mut Self| choose(&tray.proxy, &message)),
                    ..StandardItem::default()
                }
                .into(),
            };
            entries(&self.workflows).into_iter().map(item).collect()
        }
    }

    pub struct Tray(Handle<Item>);

    impl Tray {
        /// `None` when the desktop has no tray, such as GNOME without an
        /// extension.
        pub fn new(proxy: Proxy, workflows: Vec<String>) -> Option<Self> {
            Item { proxy, workflows }.spawn().map(Tray).map_err(|e| log::info!("no tray: {e}")).ok()
        }

        /// Shows the menu in the current language and with these workflows.
        pub fn refresh(&mut self, workflows: Vec<String>) {
            self.0.update(|item| item.workflows = workflows);
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray(TrayIcon);

    fn menu(workflows: &[String]) -> Box<Menu> {
        let menu = Menu::new();
        for entry in entries(workflows) {
            let added = match entry {
                None => menu.append(&PredefinedMenuItem::separator()),
                // An ampersand would mark the next letter as a shortcut.
                Some((message, label)) => {
                    menu.append(&MenuItem::with_id(message, label.replace('&', "&&"), true, None))
                }
            };
            if let Err(e) = added {
                log::warn!("incomplete tray menu: {e}");
            }
        }
        Box::new(menu)
    }

    impl Tray {
        pub fn new(proxy: Proxy, workflows: Vec<String>) -> Option<Self> {
            let on_click = proxy.clone();
            let on_menu = move |event: MenuEvent| choose(&proxy, event.id.as_ref());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(on_menu)));
            TrayIconEvent::set_event_handler(Some(move |event| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } =
                    event
                {
                    choose(&on_click, "show");
                }
            }));
            let icon = tray_icon::Icon::from_rgba(crate::icon::draw(32).into_raw(), 32, 32).ok()?;
            TrayIconBuilder::new()
                .with_menu(menu(&workflows))
                .with_menu_on_left_click(false)
                .with_tooltip("PickPic")
                .with_icon(icon)
                .build()
                .map(Tray)
                .map_err(|e| log::error!("no tray: {e}"))
                .ok()
        }

        pub fn refresh(&mut self, workflows: Vec<String>) {
            self.0.set_menu(Some(menu(&workflows)));
        }
    }
}

pub use imp::Tray;

#[cfg(test)]
mod tests {
    use super::*;
    use pickpic_core::config::Trigger;

    #[test]
    fn every_menu_entry_is_understood() {
        let list = entries(&["For the docs".to_owned()]);
        let commands: Vec<_> = list.iter().flatten().map(|(message, _)| Command::from_message(message)).collect();
        assert_eq!(commands.len(), Action::starting().count() + 6);
        assert!(commands.iter().all(Option::is_some));
        let named = |c: &Option<Command>| matches!(c, Some(Command::RunAsIs(Trigger::Workflow(name))) if name == "For the docs");
        assert_eq!(commands.iter().filter(|c| named(c)).count(), 1);
    }
}
