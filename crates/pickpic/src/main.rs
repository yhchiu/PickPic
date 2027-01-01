// Released builds must not open a console window beside the interface.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod cli;
mod clipboard;
mod gui;
mod hotkeys;
mod icon;
mod inside;
mod logging;
mod raster;
mod reading;
mod recorder;
mod secrets;
mod select;
mod tasks;
mod tray;
mod views;

use anyhow::{ensure, Context as _, Result};
use app::{App, Command};
use cli::{Area, Cli};
use pickpic_core::batch::Batch;
use pickpic_core::combine::Combine;
use pickpic_core::config::{Paths, Settings};
use pickpic_core::output::{self, Format};
use pickpic_core::split::Split;
use pickpic_core::RgbaImage;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tasks::Meta;

fn main() -> ExitCode {
    pickpic_platform::attach_console();
    let cli = match cli::parse(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(e) => {
            eprintln!("pickpic: {e:#}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    let result = match cli {
        Cli::Help => {
            print!("{}", cli::USAGE);
            Ok(())
        }
        Cli::Version => {
            println!("pickpic {}", env!("CARGO_PKG_VERSION"));
            println!("Copyright (C) Yu-Hsiung Chiu");
            println!("https://github.com/yhchiu/PickPic");
            println!("License GPLv3: GNU GPL version 3 <https://gnu.org/licenses/gpl-3.0.html>");
            println!("This is free software; there is NO WARRANTY, to the extent permitted by law.");
            Ok(())
        }
        Cli::Capture { area, output, cursor, delay, quality, effects } => {
            std::thread::sleep(std::time::Duration::from_secs_f64(delay));
            capture(area, &output, cursor, quality, &effects)
        }
        Cli::ReadText(file) => reading::print(&file),
        Cli::Checksum(file) => views::tools::print(&file),
        Cli::Apply { name, files, folder } => apply(&name, files, folder),
        Cli::Combine { files, output, options, quality } => combine(&files, &output, &options, quality),
        Cli::Split { files, options, folder } => split(&files, &options, folder.as_deref()),
        Cli::Start { hidden } => start(None, hidden),
        Cli::Message(message) => start(Some(message), true),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::error!("{e:#}");
            eprintln!("pickpic: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Captures without showing anything.
fn capture(area: Area, path: &Path, cursor: bool, quality: Option<u8>, effects: &str) -> Result<()> {
    let desktop = pickpic_platform::Screen::open()?.desktop(cursor)?;
    let rect = match area {
        Area::Fullscreen => desktop.area,
        Area::Monitor => desktop.current_monitor().context("no monitor was found")?.rect,
        Area::Window => desktop.active.as_ref().context("there is no active window")?.rect,
        Area::Region(rect) => rect,
    };
    let image = desktop.crop(rect).context("the area is outside the screen")?;
    let format = format_of(path)?;
    let settings = settings();
    let image = tasks::with_effects(&image, effects, &Meta::default(), &settings)?;
    write(&image, path, format, &settings, quality)
}

/// Joins pictures into one.
fn combine(files: &[PathBuf], path: &Path, options: &Combine, quality: Option<u8>) -> Result<()> {
    let format = format_of(path)?;
    // Whoever forgets the name of the result should not lose a picture.
    let same = |file: &PathBuf| matches!((file.canonicalize(), path.canonicalize()), (Ok(a), Ok(b)) if a == b);
    ensure!(!files.iter().any(same), "the result would replace {}", path.display());
    let image = options.files(files, || true)?;
    write(&image, path, format, &settings(), quality)
}

fn settings() -> Settings {
    Settings::load(&Paths::discover(pickpic_platform::user_dirs()).settings_file())
}

fn format_of(path: &Path) -> Result<Format> {
    Format::from_path(path).context("the file name must end in .png, .jpg, .webp or .bmp")
}

fn write(image: &RgbaImage, path: &Path, format: Format, settings: &Settings, quality: Option<u8>) -> Result<()> {
    let compression = settings.output.compression.clone();
    let compression = match quality {
        Some(quality) => compression.with_quality(quality),
        None => compression,
    };
    std::fs::write(path, output::encode(image, format, &compression)?)
        .with_context(|| format!("cannot write {}", path.display()))
}

/// Applies image effects to files, and prints where the results are.
fn apply(name: &str, files: Vec<PathBuf>, folder: Option<PathBuf>) -> Result<()> {
    let settings = settings();
    let preset = settings.preset(name)?.context("there are no effects without a name")?.clone();
    let count = files.len();
    let mut failed = 0;
    Batch { files, preset, folder, settings }.run(&Default::default(), |file, result| match result {
        Ok(path) => println!("{}", path.display()),
        Err(e) => {
            failed += 1;
            eprintln!("pickpic: {}: {e:#}", file.display());
        }
    });
    ensure!(failed == 0, "{failed} of {count} files did not work");
    Ok(())
}

/// Cuts pictures into several, and prints where those are.
fn split(files: &[PathBuf], options: &Split, folder: Option<&Path>) -> Result<()> {
    let compression = settings().output.compression;
    let mut failed = 0;
    for file in files {
        let result = options.file(file, folder, &compression, |path| {
            println!("{}", path.display());
            true
        });
        if let Err(e) = result {
            failed += 1;
            eprintln!("pickpic: {}: {e:#}", file.display());
        }
    }
    ensure!(failed == 0, "{failed} of {} files did not work", files.len());
    Ok(())
}

/// Hands the message to a running instance or becomes the instance.
fn start(message: Option<String>, hidden: bool) -> Result<()> {
    // A second start with --hidden (autostart) has nothing to do.
    let outgoing = message.as_deref().unwrap_or(if hidden { "" } else { "show" });
    match pickpic_platform::ipc_send(outgoing) {
        Ok(true) => return Ok(()),
        Ok(false) if outgoing == "quit" => return Ok(()),
        Ok(false) => {}
        Err(e) => eprintln!("pickpic: cannot check for a running instance: {e:#}"),
    }

    let paths = Paths::discover(pickpic_platform::user_dirs());
    logging::start(&paths.data.join("pickpic.log"));
    let settings = Settings::load(&paths.settings_file());
    app::apply_language(settings.general.language);

    let event_loop =
        winit::event_loop::EventLoop::<Command>::with_user_event().build().context("cannot connect to the desktop")?;
    let proxy = event_loop.create_proxy();
    let listener = proxy.clone();
    let listening = pickpic_platform::ipc_listen(move |message| {
        if let Some(command) = Command::from_message(&message) {
            let _ = listener.send_event(command);
        }
    });
    if let Err(e) = listening {
        log::warn!("other instances cannot reach this one: {e:#}");
    }
    let hidden = hidden || settings.general.start_hidden;
    let first = message.as_deref().and_then(Command::from_message);
    let mut app = App::new(settings, paths, proxy, hidden, first.into_iter().collect());
    event_loop.run_app(&mut app).context("the event loop failed")
}
