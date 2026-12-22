//! Runs against a real X server, normally Xvfb: `xvfb-run cargo test`.
#![cfg(target_os = "linux")]

use pickpic_core::{output::rgb, Rect};
use pickpic_platform::{ipc_listen, ipc_send, Screen};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

const AREA: Rect = Rect::new(40, 60, 200, 120);

#[test]
fn captures_windows_pixels_pointer_and_focus() {
    if std::env::var_os("DISPLAY").is_none() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        eprintln!("skipped: needs an X11 display");
        return;
    }
    let (conn, screen) = x11rb::connect(None).unwrap();
    let screen = &conn.setup().roots[screen];
    let window = conn.generate_id().unwrap();
    let options = CreateWindowAux::new().background_pixel(0x00c8_6432).override_redirect(1);
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        window,
        screen.root,
        AREA.x as i16,
        AREA.y as i16,
        AREA.w as u16,
        AREA.h as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &options,
    )
    .unwrap();
    conn.change_property8(PropMode::REPLACE, window, AtomEnum::WM_NAME, AtomEnum::STRING, b"target").unwrap();
    conn.map_window(window).unwrap();
    conn.warp_pointer(x11rb::NONE, screen.root, 0, 0, 0, 0, 100, 100).unwrap();
    conn.sync().unwrap();

    let ours = Screen::open().unwrap();
    let desktop = ours.desktop(false).unwrap();
    let orange = rgb(200, 100, 50);
    assert_eq!(desktop.image.dimensions(), (desktop.area.w, desktop.area.h));
    assert_eq!(desktop.crop(Rect::new(41, 61, 1, 1)).unwrap().get_pixel(0, 0), &orange);
    assert_eq!(desktop.cursor, Some((100, 100)));
    assert!(desktop.windows.iter().any(|w| w.title == "target" && w.rect == AREA), "{:?}", desktop.windows);

    // A region hanging off the screen is padded, not shifted.
    let edge = ours.capture(Rect::new(-10, 50, 100, 20), false).unwrap();
    assert_eq!(edge.dimensions(), (100, 20));
    assert_eq!(edge.get_pixel(5, 15), &rgb(0, 0, 0));
    assert_eq!(edge.get_pixel(55, 15), &orange);
    assert!(ours.capture(Rect::new(-500, -500, 10, 10), false).is_err());

    // The pointer only appears when asked for.
    let around = Rect::new(80, 80, 60, 60);
    let plain = ours.capture(around, false).unwrap();
    assert!(plain.pixels().all(|p| *p == orange));
    assert!(ours.capture(around, true).unwrap() != plain);

    let previous = ours.take_focus(window as u64).expect("the window is viewable");
    assert_eq!(conn.get_input_focus().unwrap().reply().unwrap().focus, window);
    ours.restore_focus(previous);
    assert_ne!(conn.get_input_focus().unwrap().reply().unwrap().focus, window);
}

#[test]
fn messages_reach_the_running_instance() {
    let dir = std::env::temp_dir().join(format!("pickpic-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::env::set_var("XDG_RUNTIME_DIR", &dir);

    assert!(!ipc_send("nobody").unwrap());
    let (sender, receiver) = std::sync::mpsc::channel();
    ipc_listen(move |m| sender.send(m).unwrap()).unwrap();
    assert!(ipc_send("region 區域").unwrap());
    assert_eq!(receiver.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), "region 區域");

    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(ipc_send("x").is_err(), "a directory open to others is refused");
    std::fs::remove_dir_all(&dir).unwrap();
}
