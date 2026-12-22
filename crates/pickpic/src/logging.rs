//! A small log file, since a GUI program on Windows has no standard error.

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

struct Logger(Mutex<Option<File>>);

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        // Libraries only get to report problems.
        metadata.level() <= Level::Warn || metadata.target().starts_with("pickpic")
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("{:5} {}: {}\n", record.level(), record.target(), record.args());
        let _ = std::io::stderr().write_all(line.as_bytes());
        if let Ok(mut file) = self.0.lock() {
            if let Some(file) = file.as_mut() {
                let _ = file.write_all(line.as_bytes());
            }
        }
    }

    fn flush(&self) {}
}

/// Starts a fresh log; `PICKPIC_LOG=debug` makes it verbose.
pub fn start(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let logger = Logger(Mutex::new(File::create(path).ok()));
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        let level = std::env::var("PICKPIC_LOG").ok().and_then(|v| v.parse().ok());
        log::set_max_level(level.unwrap_or(LevelFilter::Info));
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}");
        default(info);
    }));
}
