//! Shares the screen of a real Wayland desktop. Needs one that agrees without a
//! question, see tools/e2e-wayland.sh.
#![cfg(target_os = "linux")]

use pickpic_core::Rect;
use pickpic_platform::Cast;
use std::time::Duration;

struct Printer;

impl log::Log for Printer {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("pickpic")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            println!("{}", record.args());
        }
    }

    fn flush(&self) {}
}

#[test]
#[ignore = "needs a Wayland desktop"]
fn a_shared_screen_can_be_seen() {
    log::set_logger(&Printer).unwrap();
    log::set_max_level(log::LevelFilter::Debug);
    let (cast, token) = Cast::ask(true, 15, None).unwrap().expect("nobody declines");
    let (w, h) = cast.size();
    println!("{w} × {h} at {:?}, window: {}, token: {token:?}", cast.place(), cast.is_window());
    assert!(w > 0 && h > 0 && !cast.ended());
    let whole = cast.capture(Rect::new(0, 0, w, h)).unwrap();
    if let Some(file) = std::env::var_os("PICKPIC_SHOT") {
        whole.save(file).unwrap();
    }
    assert!(whole.pixels().any(|pixel| pixel.0 != [0, 0, 0, 255]), "it is not black");
    let begun = std::time::Instant::now();
    while begun.elapsed() < Duration::from_secs(1) {
        cast.capture(Rect::new(10, 10, 100, 100)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!cast.ended());
}
