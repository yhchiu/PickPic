//! External programs that work on a saved capture.

use crate::i18n::t;
use crate::{naming, output};
use anyhow::{anyhow, ensure, Context as _, Result};
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const INPUT: &str = "$input";
const OUTPUT: &str = "$output";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Program {
    /// Unique, since the after-capture tasks refer to it.
    pub name: String,
    pub path: String,
    /// Separated by spaces, with double quotes around parts that contain some.
    /// `$input` is the capture and `$output` a new file beside it, which
    /// replaces the capture in later steps.
    pub arguments: String,
    /// Extension of `$output`; empty for that of the capture.
    pub output_extension: String,
    /// Whether later steps wait for the program to end.
    pub wait: bool,
}

impl Default for Program {
    fn default() -> Self {
        Self {
            name: String::new(),
            path: String::new(),
            arguments: INPUT.into(),
            output_extension: String::new(),
            wait: true,
        }
    }
}

impl Program {
    /// Returns the file to continue with.
    pub fn run(&self, input: &Path) -> Result<PathBuf> {
        self.try_run(input).with_context(|| self.name.clone())
    }

    fn try_run(&self, input: &Path) -> Result<PathBuf> {
        // Windows copies paths with quotes around them.
        let program = self.path.trim().trim_matches('"');
        ensure!(!program.is_empty(), t("no program is chosen", "尚未選擇程式").to_owned());
        let output = self.arguments.contains(OUTPUT).then(|| self.output_path(input));
        let mut command = Command::new(program);
        for part in split(&self.arguments)? {
            command.arg(fill(&part, input, output.as_deref()));
        }
        hide_console(&mut command);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        let cannot_start = || format!("{}: {program}", t("cannot be started", "無法啟動"));
        if !self.wait {
            let mut child = command.stderr(Stdio::null()).spawn().with_context(cannot_start)?;
            // Otherwise it would stay behind as a zombie on Unix.
            std::thread::spawn(move || child.wait());
            return Ok(input.to_owned());
        }
        let result = command.stderr(Stdio::piped()).output().with_context(cannot_start)?;
        if !result.status.success() {
            let text = String::from_utf8_lossy(&result.stderr);
            let reason = text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
            let reason: String = reason.chars().take(200).collect();
            return Err(anyhow!("{} ({}) {reason}", t("reported a failure", "執行失敗"), result.status));
        }
        let Some(output) = output else { return Ok(input.to_owned()) };
        let written = std::fs::metadata(&output).is_ok_and(|m| m.len() > 0);
        ensure!(written, t("wrote no output file", "沒有產生輸出檔").to_owned());
        Ok(output)
    }

    fn output_path(&self, input: &Path) -> PathBuf {
        let wanted = self.output_extension.trim().trim_start_matches('.');
        let kept = || input.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        let extension = if wanted.is_empty() { kept() } else { naming::sanitize(wanted) };
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        output::free_path(input.parent().unwrap_or(Path::new("")), &stem, &extension)
    }
}

/// Runs the programs in order, each on the result of the one before. Stops at
/// the first failure and returns the file as it was then.
pub fn run_all(programs: &[Program], file: PathBuf) -> (PathBuf, Result<()>) {
    let mut file = file;
    for program in programs {
        log::debug!("running {} on {}", program.name, file.display());
        match program.run(&file) {
            Ok(next) => file = next,
            Err(e) => return (file, Err(e)),
        }
    }
    (file, Ok(()))
}

/// Keeps console programs from flashing a window.
pub fn hide_console(_command: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(_command, CREATE_NO_WINDOW);
    }
}

/// Backslashes stay as they are, since Windows paths are full of them.
fn split(arguments: &str) -> Result<Vec<String>> {
    let mut parts = Vec::new();
    let mut part: Option<String> = None;
    let mut quoted = false;
    for c in arguments.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                part.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => parts.extend(part.take()),
            c => part.get_or_insert_default().push(c),
        }
    }
    ensure!(!quoted, t("a quote is missing in the arguments", "參數少了一個引號").to_owned());
    parts.extend(part);
    Ok(parts)
}

/// Replaces the variables of one argument. This happens after splitting and in
/// a single pass, so nothing in a file name is taken for syntax.
fn fill(part: &str, input: &Path, output: Option<&Path>) -> OsString {
    let mut result = OsString::new();
    let mut rest = part;
    while let Some(at) = rest.find('$') {
        let (before, from) = rest.split_at(at);
        result.push(before);
        let (value, length): (&OsStr, usize) = match output {
            _ if from.starts_with(INPUT) => (input.as_os_str(), INPUT.len()),
            Some(output) if from.starts_with(OUTPUT) => (output.as_os_str(), OUTPUT.len()),
            _ => (OsStr::new("$"), 1),
        };
        result.push(value);
        rest = &from[length..];
    }
    result.push(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_a_command_line() {
        assert_eq!(split(r#" -a  "b c" d"e f"g "" "#).unwrap(), ["-a", "b c", "de fg", ""]);
        assert_eq!(split(r"C:\a\b.exe").unwrap(), [r"C:\a\b.exe"]);
        assert!(split("").unwrap().is_empty());
        assert!(split("a \"b").is_err());
    }

    #[test]
    fn file_names_are_never_taken_for_syntax() {
        let input = Path::new("/x/a \"b\" $output.png");
        assert_eq!(fill("$input", input, Some(Path::new("/x/o.png"))), input.as_os_str());
        assert_eq!(fill("--in=$input,$output;$5", Path::new("i"), Some(Path::new("o"))), "--in=i,o;$5");
        assert_eq!(fill("$output", Path::new("i"), None), "$output");
    }

    #[cfg(unix)]
    mod running {
        use super::*;

        fn shell(name: &str, script: &str) -> Program {
            Program {
                name: name.into(),
                path: "sh".into(),
                arguments: format!("-c \"{script}\" sh $input"),
                ..Program::default()
            }
        }

        fn sample(dir: &Path) -> PathBuf {
            let file = dir.join("a b.txt");
            std::fs::write(&file, "one").unwrap();
            file
        }

        #[test]
        fn a_program_can_change_the_file_in_place_or_write_another() {
            let dir = tempfile::tempdir().unwrap();
            let file = sample(dir.path());
            let edit = shell("edit", "printf two >> '$input'");
            let copy = Program {
                arguments: "$input $output".into(),
                path: "cp".into(),
                output_extension: ".bak".into(),
                ..edit.clone()
            };
            let same = Program { output_extension: String::new(), ..copy.clone() };
            let (result, status) = run_all(&[edit, copy, same], file.clone());
            status.unwrap();
            assert_eq!(result, dir.path().join("a b (2).bak"));
            assert_eq!(std::fs::read_to_string(&result).unwrap(), "onetwo");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "onetwo");
        }

        #[test]
        fn a_failure_stops_the_rest_and_keeps_the_file() {
            let dir = tempfile::tempdir().unwrap();
            let file = sample(dir.path());
            let bad = shell("bad", "echo out of luck >&2; exit 3");
            let after = shell("after", "printf two >> '$input'");
            let (result, status) = run_all(&[bad, after], file.clone());
            let message = format!("{:#}", status.unwrap_err());
            assert!(message.contains("bad") && message.contains("out of luck"), "{message}");
            assert_eq!(result, file);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "one");
        }

        #[test]
        fn missing_programs_and_output_are_reported() {
            let dir = tempfile::tempdir().unwrap();
            let file = sample(dir.path());
            let missing = Program { path: "/nonexistent/program".into(), ..Program::default() };
            assert!(format!("{:#}", missing.run(&file).unwrap_err()).contains("/nonexistent/program"));
            assert!(Program::default().run(&file).is_err());
            let lazy = Program { path: "true".into(), arguments: "$output".into(), ..Program::default() };
            assert!(lazy.run(&file).is_err());
        }

        #[test]
        fn does_not_wait_unless_asked_to() {
            let dir = tempfile::tempdir().unwrap();
            let file = sample(dir.path());
            let slow = Program { path: "sleep".into(), arguments: "5".into(), wait: false, ..Program::default() };
            let start = std::time::Instant::now();
            assert_eq!(slow.run(&file).unwrap(), file);
            assert!(start.elapsed().as_secs() < 3);
        }
    }
}
