//! The notification area icon and its menu.

use crate::app::{Command, Proxy};
use pickpic_core::config::Action;
use pickpic_core::i18n::t;

/// Menu entries in order; `None` is a separator.
fn entries() -> Vec<Option<(&'static str, String)>> {
    let mut list: Vec<_> = Action::ALL.iter().map(|a| Some((a.id(), a.label().to_owned()))).collect();
    list.push(None);
    list.push(Some(("folder", t("Open screenshots folder", "開啟截圖資料夾").to_owned())));
    list.push(Some(("show", t("Open PickPic", "開啟 PickPic").to_owned())));
    list.push(None);
    list.push(Some(("quit", t("Quit", "結束").to_owned())));
    list
}

fn choose(proxy: &Proxy, id: &str) {
    if let Some(command) = Command::from_id(id) {
        let _ = proxy.send_event(command);
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::StandardItem;
    use ksni::MenuItem;

    struct Item(Proxy);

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
            choose(&self.0, "show");
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let item = |entry| match entry {
                None => MenuItem::Separator,
                Some((id, label)) => StandardItem {
                    label,
                    activate: Box::new(move |tray: &mut Self| choose(&tray.0, id)),
                    ..StandardItem::default()
                }
                .into(),
            };
            entries().into_iter().map(item).collect()
        }
    }

    pub struct Tray(Handle<Item>);

    impl Tray {
        /// `None` when the desktop has no tray, such as GNOME without an
        /// extension.
        pub fn new(proxy: Proxy) -> Option<Self> {
            Item(proxy).spawn().map(Tray).map_err(|e| log::info!("no tray: {e}")).ok()
        }

        /// Shows the menu in the current language.
        pub fn refresh(&mut self) {
            self.0.update(|_| ());
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray(TrayIcon);

    fn menu() -> Box<Menu> {
        let menu = Menu::new();
        for entry in entries() {
            let added = match entry {
                None => menu.append(&PredefinedMenuItem::separator()),
                Some((id, label)) => menu.append(&MenuItem::with_id(id, label, true, None)),
            };
            if let Err(e) = added {
                log::warn!("incomplete tray menu: {e}");
            }
        }
        Box::new(menu)
    }

    impl Tray {
        pub fn new(proxy: Proxy) -> Option<Self> {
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
                .with_menu(menu())
                .with_menu_on_left_click(false)
                .with_tooltip("PickPic")
                .with_icon(icon)
                .build()
                .map(Tray)
                .map_err(|e| log::error!("no tray: {e}"))
                .ok()
        }

        pub fn refresh(&mut self) {
            self.0.set_menu(Some(menu()));
        }
    }
}

pub use imp::Tray;
