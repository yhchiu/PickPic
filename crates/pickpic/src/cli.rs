//! Command line parsing.

use anyhow::{bail, Context as _, Result};
use pickpic_core::combine::{Align, Combine};
use pickpic_core::config::Action;
use pickpic_core::split::Split;
use pickpic_core::Rect;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "\
PickPic — screen capture, annotation and sharing

Usage:
  pickpic [--hidden]          Start, or show the window of the running instance
  pickpic ACTION              Run an action, starting PickPic if necessary
  pickpic workflow NAME       Run a workflow by its name
  pickpic open FILE           Edit an image
  pickpic upload FILE         Upload a file to the chosen destination
  pickpic print FILE          Show how an image will be printed, and print it
  pickpic read-text FILE      Print the text in an image
  pickpic apply NAME FILE... [-o FOLDER]
                              Apply the image effects of that name to files. The
                              results go to the folder, or to one next to each
                              file. No file is ever changed or replaced
  pickpic combine FILE... -o FILE [--across] [--per-line NUMBER] [--gap PIXELS]
                  [--align start|middle|end] [--same-size] [--background RRGGBB]
                  [--quality 1-100]
                              Join pictures into one, below each other or side by
                              side
  pickpic split FILE... [--columns NUMBER] [--rows NUMBER] [-o FOLDER]
  pickpic split FILE... [--width PIXELS] [--height PIXELS] [-o FOLDER]
                              Cut pictures into several, by their number or their
                              size. They go to the folder, or to a new one next to
                              each file
  pickpic checksum FILE       Print CRC-32, MD5, SHA-1, SHA-256 and SHA-512
  pickpic pause               Pause or resume the recording in progress
  pickpic show|folder|quit    Control the running instance
  pickpic capture [AREA] -o FILE [--cursor] [--delay SECONDS] [--quality 1-100]
                  [--effects NAME]
                              Capture straight to a file, without any window.
                              The quality is for JPEG and lossy WebP; without
                              it, the settings of the program apply. Image
                              effects are only applied if they are named here
Actions:
  region fullscreen monitor window last-region scrolling record
  color-picker scan-qr read-text pin-region ruler
  auto-capture (starts or stops it)
  upload-clipboard (shows it first)
Areas:
  fullscreen (default), monitor, window, or X,Y,WIDTHxHEIGHT
";

#[derive(Debug, PartialEq)]
pub enum Area {
    Fullscreen,
    Monitor,
    Window,
    Region(Rect),
}

#[derive(Debug, PartialEq)]
pub enum Cli {
    Help,
    Version,
    Start {
        hidden: bool,
    },
    /// Text understood by [`crate::app::Command::from_message`].
    Message(String),
    ReadText(PathBuf),
    Checksum(PathBuf),
    /// The image effects of this name.
    Apply {
        name: String,
        files: Vec<PathBuf>,
        folder: Option<PathBuf>,
    },
    /// Pictures into a new one.
    Combine {
        files: Vec<PathBuf>,
        output: PathBuf,
        options: Combine,
        quality: Option<u8>,
    },
    /// Pictures into several.
    Split {
        files: Vec<PathBuf>,
        options: Split,
        folder: Option<PathBuf>,
    },
    Capture {
        area: Area,
        output: PathBuf,
        cursor: bool,
        delay: f64,
        quality: Option<u8>,
        /// Name of the image effects; empty for none.
        effects: String,
    },
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Cli> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else { return Ok(Cli::Start { hidden: false }) };
    let cli = match first.as_str() {
        "-h" | "--help" | "help" => Cli::Help,
        "-V" | "--version" => Cli::Version,
        "--hidden" => Cli::Start { hidden: true },
        "open" | "upload" | "print" => {
            let file = args.next().with_context(|| format!("{first} needs a file"))?;
            // The running instance has a different working directory.
            let path = std::path::absolute(Path::new(&file))?;
            Cli::Message(format!("{first}\n{}", path.to_str().context("the path is not valid Unicode")?))
        }
        "workflow" => Cli::Message(format!("workflow\n{}", args.next().context("workflow needs a name")?)),
        "read-text" => match args.next() {
            Some(file) => Cli::ReadText(file.into()),
            None => Cli::Message(first),
        },
        "checksum" => Cli::Checksum(args.next().context("checksum needs a file")?.into()),
        "apply" => return parse_apply(args),
        "combine" => return parse_combine(args),
        "split" => return parse_split(args),
        "capture" => return parse_capture(args),
        "show" | "folder" | "quit" => Cli::Message(first),
        id if Action::from_id(id).is_some() => Cli::Message(first),
        // Files dropped onto the program icon.
        file if Path::new(file).is_file() => return parse(["open".to_owned(), first]),
        other => bail!("unknown command {other:?}"),
    };
    if let Some(extra) = args.next() {
        bail!("unexpected argument {extra:?}");
    }
    Ok(cli)
}

fn parse_apply(mut args: impl Iterator<Item = String>) -> Result<Cli> {
    let name = args.next().filter(|name| !name.is_empty()).context("apply needs the name of image effects")?;
    let (mut files, mut folder) = (Vec::new(), None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" | "--output" => folder = Some(args.next().context("--output needs a folder")?.into()),
            _ => add_files(&mut files, arg)?,
        }
    }
    if files.is_empty() {
        bail!("apply needs a file");
    }
    Ok(Cli::Apply { name, files, folder })
}

fn add_files(files: &mut Vec<PathBuf>, arg: String) -> Result<()> {
    // Shells do this, except on Windows.
    if cfg!(windows) && arg.contains(['*', '?']) {
        let found = matching(Path::new(&arg));
        if found.is_empty() {
            bail!("no file matches {arg}");
        }
        files.extend(found);
    } else {
        files.push(arg.into());
    }
    Ok(())
}

fn parse_combine(mut args: impl Iterator<Item = String>) -> Result<Cli> {
    let (mut files, mut output, mut quality, mut options) = (Vec::new(), None, None, Combine::default());
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().with_context(|| format!("{arg} needs {what}"));
        match arg.as_str() {
            "-o" | "--output" => output = Some(value("a file")?.into()),
            "--across" => options.across = true,
            "--same-size" => options.same_size = true,
            "--per-line" => options.per_line = value("a number")?.parse().context("invalid number of pictures")?,
            "--gap" => {
                let gap = value("a number of pixels")?.parse().ok();
                options.gap = gap.filter(|gap| *gap <= Combine::WIDEST_GAP).context("invalid gap")?;
            }
            "--align" => {
                options.align = match value("start, middle or end")?.as_str() {
                    "start" => Align::Start,
                    "middle" => Align::Middle,
                    "end" => Align::End,
                    other => bail!("invalid alignment {other:?}"),
                }
            }
            "--background" => options.background = Some(parse_color(&value("a color")?).context("invalid color")?),
            "--quality" => quality = Some(parse_quality(&value("a number from 1 to 100")?)?),
            option if option.starts_with("--") => bail!("unknown option {option}"),
            _ => add_files(&mut files, arg)?,
        }
    }
    if files.is_empty() {
        bail!("combine needs files");
    }
    Ok(Cli::Combine { files, output: output.context("combine needs -o FILE")?, options, quality })
}

fn parse_split(mut args: impl Iterator<Item = String>) -> Result<Cli> {
    let (mut files, mut folder) = (Vec::new(), None);
    let [mut columns, mut rows, mut width, mut height] = [None; 4];
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().with_context(|| format!("{arg} needs {what}"));
        let place = match arg.as_str() {
            "-o" | "--output" => {
                folder = Some(value("a folder")?.into());
                continue;
            }
            "--columns" => &mut columns,
            "--rows" => &mut rows,
            "--width" => &mut width,
            "--height" => &mut height,
            option if option.starts_with("--") => bail!("unknown option {option}"),
            _ => {
                add_files(&mut files, arg)?;
                continue;
            }
        };
        let number = value("a number")?.parse().ok().filter(|number| *number > 0);
        *place = Some(number.with_context(|| format!("invalid number for {arg}"))?);
    }
    let options = match (columns.or(rows), width.or(height)) {
        (Some(_), None) => {
            Split { by_size: false, columns: columns.unwrap_or(1), rows: rows.unwrap_or(1), ..Split::default() }
        }
        (None, Some(_)) => {
            Split { by_size: true, width: width.unwrap_or(0), height: height.unwrap_or(0), ..Split::default() }
        }
        (None, None) => bail!("split needs --columns, --rows, --width or --height"),
        (Some(_), Some(_)) => bail!("split takes a number of pictures or their size, not both"),
    };
    if files.is_empty() {
        bail!("split needs a file");
    }
    Ok(Cli::Split { files, options, folder })
}

fn parse_color(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    let value = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == 6 && !digits.starts_with('+'))?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

fn parse_quality(text: &str) -> Result<u8> {
    text.parse().ok().filter(|quality| (1..=100).contains(quality)).context("invalid quality")
}

/// The files in a folder whose names fit a pattern with `*` and `?`, in order.
fn matching(pattern: &Path) -> Vec<PathBuf> {
    let folder = pattern.parent().unwrap_or(Path::new(""));
    let name = pattern.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let listed = std::fs::read_dir(if folder.as_os_str().is_empty() { Path::new(".") } else { folder });
    let names = listed.into_iter().flatten().flatten().map(|entry| entry.file_name());
    let mut found: Vec<PathBuf> = names
        .filter(|found| fits(&name, &found.to_string_lossy().to_lowercase()))
        .map(|found| folder.join(found))
        .filter(|path| path.is_file())
        .collect();
    found.sort();
    found
}

fn fits(pattern: &str, name: &str) -> bool {
    let mut rest = pattern.chars();
    match rest.next() {
        None => name.is_empty(),
        Some('*') => name.char_indices().any(|(at, _)| fits(rest.as_str(), &name[at..])) || fits(rest.as_str(), ""),
        Some(c) => {
            let mut letters = name.chars();
            letters.next().is_some_and(|letter| c == '?' || c == letter) && fits(rest.as_str(), letters.as_str())
        }
    }
}

fn parse_capture(mut args: impl Iterator<Item = String>) -> Result<Cli> {
    let (mut area, mut output, mut cursor, mut delay) = (Area::Fullscreen, None, false, 0.0);
    let (mut quality, mut effects) = (None, String::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" | "--output" => output = Some(args.next().context("--output needs a file")?.into()),
            "--cursor" => cursor = true,
            "--delay" => {
                let text = args.next().context("--delay needs a number of seconds")?;
                delay = text.parse().ok().filter(|d| (0.0..=3600.0).contains(d)).context("invalid delay")?;
            }
            "--quality" => {
                quality = Some(parse_quality(&args.next().context("--quality needs a number from 1 to 100")?)?);
            }
            "--effects" => effects = args.next().context("--effects needs a name")?,
            "fullscreen" => area = Area::Fullscreen,
            "monitor" => area = Area::Monitor,
            "window" => area = Area::Window,
            region => area = Area::Region(parse_region(region).with_context(|| format!("invalid area {region:?}"))?),
        }
    }
    Ok(Cli::Capture { area, output: output.context("capture needs -o FILE")?, cursor, delay, quality, effects })
}

fn parse_region(text: &str) -> Option<Rect> {
    let mut parts = text.splitn(3, ',');
    let (x, y) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let (w, h) = parts.next()?.split_once('x')?;
    Some(Rect::new(x, y, w.parse().ok()?, h.parse().ok()?)).filter(|r| !r.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Result<Cli> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn parses_commands() {
        assert_eq!(run("").unwrap(), Cli::Start { hidden: false });
        assert_eq!(run("--hidden").unwrap(), Cli::Start { hidden: true });
        assert_eq!(run("scan-qr").unwrap(), Cli::Message("scan-qr".into()));
        assert_eq!(run("pause").unwrap(), Cli::Message("pause".into()));
        assert_eq!(run("read-text").unwrap(), Cli::Message("read-text".into()));
        assert_eq!(run("read-text a.png").unwrap(), Cli::ReadText("a.png".into()));
        assert_eq!(run("checksum a.iso").unwrap(), Cli::Checksum("a.iso".into()));
        assert!(run("checksum").is_err());
        let apply = |files: &[&str], folder: Option<&str>| {
            let files = files.iter().map(Into::into).collect();
            Cli::Apply { name: "Web".into(), files, folder: folder.map(Into::into) }
        };
        assert_eq!(run("apply Web a.png -o out b.jpg").unwrap(), apply(&["a.png", "b.jpg"], Some("out")));
        assert_eq!(run("apply Web a.png").unwrap(), apply(&["a.png"], None));
        assert!(run("apply").is_err() && run("apply Web").is_err() && run("apply Web a.png -o").is_err());
        let named = parse(["workflow".to_owned(), "My docs".to_owned()]);
        assert_eq!(named.unwrap(), Cli::Message("workflow\nMy docs".into()));
        assert!(run("workflow").is_err());
        assert!(run("bogus").is_err() && run("region extra").is_err() && run("open").is_err());
        assert!(matches!(run("print a.png").unwrap(), Cli::Message(message) if message.starts_with("print\n")));
        let Cli::Message(message) = run("open some/file.png").unwrap() else { panic!() };
        let path = message.strip_prefix("open\n").unwrap();
        assert!(Path::new(path).is_absolute() && path.ends_with("file.png"));
    }

    #[test]
    fn parses_what_to_combine() {
        let options = Combine::default();
        let (files, output) = (vec!["a.png".into(), "b.jpg".into()], "c.png".into());
        let expected = Cli::Combine { files, output, options, quality: None };
        assert_eq!(run("combine a.png b.jpg -o c.png").unwrap(), expected);
        let options = Combine {
            across: true,
            align: Align::Middle,
            gap: 8,
            background: Some([0x12, 0xAB, 0xFF]),
            same_size: true,
            per_line: 3,
        };
        let expected = Cli::Combine { files: vec!["a.png".into()], output: "c.jpg".into(), options, quality: Some(70) };
        let all = "--across --per-line 3 --gap 8 --align middle --same-size --background #12abFF --quality 70";
        assert_eq!(run(&format!("combine {all} -o c.jpg a.png")).unwrap(), expected);
        for bad in ["", "a.png", "-o c.png", "a.png -o", "a.png -o c.png --gap 501", "a.png -o c.png --align up"] {
            assert!(run(&format!("combine {bad}")).is_err(), "{bad}");
        }
        for bad in ["12345", "+12345", "1234567", "red", "中文"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
        assert!(run("combine a.png -o c.png --cros").is_err());
    }

    #[test]
    fn parses_how_to_split() {
        let split = |options, folder: Option<&str>| Cli::Split {
            files: vec!["a.png".into(), "b.png".into()],
            options,
            folder: folder.map(Into::into),
        };
        let grid = Split { columns: 3, rows: 1, ..Split::default() };
        assert_eq!(run("split a.png b.png --columns 3").unwrap(), split(grid, None));
        let size = Split { by_size: true, width: 0, height: 800, ..Split::default() };
        assert_eq!(run("split --height 800 a.png -o out b.png").unwrap(), split(size, Some("out")));
        for bad in ["a.png", "--rows 2", "a.png --rows", "a.png --rows 0", "a.png --rows 2 --width 9", "a.png --row 2"]
        {
            assert!(run(&format!("split {bad}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn wildcards_find_files() {
        for (pattern, name, expected) in [
            ("*.jpg", "a.jpg", true),
            ("*.jpg", ".jpg", true),
            ("*.jpg", "a.jpg.png", false),
            ("img?.*", "img1.png", true),
            ("img?.*", "img.png", false),
            ("*圖*", "截圖 1.png", true),
            ("*", "", true),
            ("a*b*c", "a-b-b-c", true),
        ] {
            assert_eq!(fits(pattern, name), expected, "{pattern} {name}");
        }
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert_eq!(matching(&source.join("CL?.r*")), [source.join("cli.rs")]);
        // Folders are left out.
        assert_eq!(matching(&source.join("app*")), [source.join("app.rs")]);
        assert_eq!(matching(&source.join("nowhere/*")), [] as [PathBuf; 0]);
    }

    #[test]
    fn parses_headless_captures() {
        let expected = Cli::Capture {
            area: Area::Region(Rect::new(-5, 10, 300, 200)),
            output: "a.png".into(),
            cursor: true,
            delay: 1.5,
            quality: Some(40),
            effects: "Web".into(),
        };
        assert_eq!(
            run("capture -5,10,300x200 -o a.png --cursor --delay 1.5 --quality 40 --effects Web").unwrap(),
            expected
        );
        for bad in [
            "capture",
            "capture 1,2,0x5 -o a",
            "capture 1,2 -o a",
            "capture -o a --delay -1",
            "capture -o a --quality 0",
            "capture -o a --effects",
        ] {
            assert!(run(bad).is_err(), "{bad}");
        }
    }
}
