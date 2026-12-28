//! Printers of CUPS, through its commands.

use crate::{Paper, PrintJob};
use anyhow::{anyhow, bail, Context as _, Result};
use pickpic_core::i18n::t;
use pickpic_core::print::pdf;
use std::io::{ErrorKind, Write};
use std::process::{Command, Stdio};

/// Those that every printer in this part of the world has, in millimetres.
const COMMON: [&str; 2] = ["A4", "Letter"];
const SIZES: [(&str, f32, f32); 22] = [
    ("A3", 297.0, 420.0),
    ("A4", 210.0, 297.0),
    ("A5", 148.0, 210.0),
    ("A6", 105.0, 148.0),
    ("B4", 257.0, 364.0),
    ("B5", 182.0, 257.0),
    ("JISB4", 257.0, 364.0),
    ("JISB5", 182.0, 257.0),
    ("ISOB4", 250.0, 353.0),
    ("ISOB5", 176.0, 250.0),
    ("Letter", 215.9, 279.4),
    ("Legal", 215.9, 355.6),
    ("Tabloid", 279.4, 431.8),
    ("Ledger", 431.8, 279.4),
    ("Executive", 184.2, 266.7),
    ("Statement", 139.7, 215.9),
    ("Postcard", 100.0, 148.0),
    ("DoublePostcard", 148.0, 200.0),
    ("4x6", 101.6, 152.4),
    ("5x7", 127.0, 177.8),
    ("8x10", 203.2, 254.0),
    ("11x17", 279.4, 431.8),
];

/// What the command prints, in English.
fn run(program: &str, arguments: &[&str], input: &[u8]) -> Result<String> {
    let mut command = Command::new(program);
    command.args(arguments).env("LC_ALL", "C").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| match e.kind() {
        ErrorKind::NotFound => anyhow!(
            "{} (cups-client)",
            t("The commands of CUPS for printing are not installed", "沒有安裝 CUPS 的列印指令")
        ),
        _ => anyhow!("cannot run {program}: {e}"),
    })?;
    let written = child.stdin.take().context("no input")?.write_all(input);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let reason = if error.trim().is_empty() { output.status.to_string() } else { error.trim().to_owned() };
        bail!("{program}: {reason}");
    }
    written.with_context(|| format!("cannot write to {program}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn printers() -> Result<(Vec<String>, Option<String>)> {
    let names: Vec<String> = run("lpstat", &["-e"], &[])?.lines().map(|line| line.trim().to_owned()).collect();
    // It fails if there is no printer at all.
    let default = run("lpstat", &["-d"], &[]).ok();
    let default = default.and_then(|text| Some(text.trim().rsplit_once(": ")?.1.to_owned()));
    Ok((names, default))
}

/// By its name in the driver, such as `A4`, `A4.Borderless`, `w288h432` in points, or
/// `iso_a4_210x297mm`.
fn paper(id: &str) -> Option<Paper> {
    let (base, kind) = id.split_once('.').unwrap_or((id, ""));
    let named = |name: &str, size| {
        let name = if kind.is_empty() { name.to_owned() } else { format!("{name} ({kind})") };
        Some(Paper { id: id.to_owned(), name, size })
    };
    if let Some((name, w, h)) = SIZES.iter().find(|(name, ..)| *name == base) {
        return named(name, (*w, *h));
    }
    let numbers = |text: &str, between: char| {
        let (w, h) = text.split_once(between)?;
        let (w, h): (f32, f32) = (w.parse().ok()?, h.parse().ok()?);
        (w > 0.0 && h > 0.0).then_some((w, h))
    };
    if let Some((w, h)) = base.strip_prefix('w').and_then(|size| numbers(size, 'h')) {
        let (w, h) = (w / 72.0 * 25.4, h / 72.0 * 25.4);
        return named(&format!("{w:.0} × {h:.0} mm"), (w, h));
    }
    // The sizes of standard names contain dots.
    let mut parts = id.rsplitn(2, '_');
    let (size, name) = (parts.next()?, parts.next()?);
    let (size, unit) = match size.strip_suffix("mm") {
        Some(size) => (size, 1.0),
        None => (size.strip_suffix("in")?, 25.4),
    };
    let (w, h) = numbers(size, 'x')?;
    let name = name.split_once('_').map_or(name, |(_, name)| name);
    Some(Paper { id: id.to_owned(), name: name.to_owned(), size: (w * unit, h * unit) })
}

/// From the lines of `lpoptions -l`, for example `PageSize/Media Size: *A4 Letter`.
fn listed(options: &str) -> (Vec<Paper>, Option<usize>) {
    let line = options.lines().find(|line| line.starts_with("PageSize") || line.starts_with("media/"));
    let choices = line.and_then(|line| line.split_once(": ")).map_or("", |(_, choices)| choices);
    let (mut papers, mut default) = (Vec::new(), None);
    for choice in choices.split_whitespace() {
        let id = choice.strip_prefix('*').unwrap_or(choice);
        if let Some(paper) = paper(id) {
            if id != choice {
                default = Some(papers.len());
            }
            papers.push(paper);
        }
    }
    if papers.is_empty() {
        papers = COMMON.iter().filter_map(|id| paper(id)).collect();
    }
    (papers, default)
}

/// `_own` is for Windows.
pub fn papers(printer: &str, _own: &[u8]) -> Result<(Vec<Paper>, Option<usize>)> {
    // Printers without a driver have no list.
    Ok(listed(&run("lpoptions", &["-p", printer, "-l"], &[]).unwrap_or_default()))
}

/// Returns whether it was not cancelled.
pub fn print(job: &PrintJob) -> Result<bool> {
    let file = pdf(job.image, job.layout)?;
    let (copies, media) = (job.copies.to_string(), format!("media={}", job.paper.id));
    // The size is right already; filters should leave it alone.
    let options = ["-d", job.printer, "-n", &copies, "-t", job.title, "-o", &media, "-o", "print-scaling=none"];
    log::info!("{}", run("lp", &options, &file)?.trim());
    Ok(true)
}

/// Windows has a dialog of the driver for this.
pub fn printer_settings(_printer: &str, _own: &[u8]) -> Result<Option<Vec<u8>>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_have_a_reason() {
        let reason = |script: &str| run("sh", &["-c", script], &[]).unwrap_err().to_string();
        assert_eq!(reason("echo 'lp: no such printer' >&2; exit 1"), "sh: lp: no such printer");
        assert!(reason("exit 3").contains('3'));
        assert!(run("no-such-program", &[], &[]).unwrap_err().to_string().contains("cups-client"));
        assert_eq!(run("cat", &[], b"abc").unwrap(), "abc");
        // One that does not even look at what it gets.
        assert!(run("true", &[], &[0; 1 << 20]).is_err());
    }

    #[test]
    fn papers_are_known_by_their_names() {
        let size = |id: &str| paper(id).map(|paper| (paper.name, paper.size.0.round(), paper.size.1.round()));
        assert_eq!(size("A4"), Some(("A4".into(), 210.0, 297.0)));
        assert_eq!(size("A4.Borderless"), Some(("A4 (Borderless)".into(), 210.0, 297.0)));
        assert_eq!(size("w288h432"), Some(("102 × 152 mm".into(), 102.0, 152.0)));
        assert_eq!(size("iso_a5_148x210mm"), Some(("a5".into(), 148.0, 210.0)));
        assert_eq!(size("na_letter_8.5x11in"), Some(("letter".into(), 216.0, 279.0)));
        for unknown in ["Custom.WIDTHxHEIGHT", "A4Small", "EnvC5", "w0h9", "", "x_1x2", "custom_min_3xmm"] {
            assert_eq!(paper(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn the_paper_of_the_printer_is_found_in_the_list() {
        let text =
            "Duplex/2-Sided: *None Long\nPageSize/Page Size: Custom.WIDTHxHEIGHT Letter *A4 Odd A5\nInk/Ink: *Yes";
        let (papers, default) = listed(text);
        assert_eq!(papers.iter().map(|paper| paper.id.as_str()).collect::<Vec<_>>(), ["Letter", "A4", "A5"]);
        assert_eq!(default, Some(1));
        // One that we do not know the size of.
        assert_eq!(listed("PageSize/Page Size: *Odd A5").1, None);
        assert_eq!(listed("").0.len(), 2);
    }
}
