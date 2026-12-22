//! Capture history: one JSON object per line, appended as captures happen.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    /// Unix milliseconds; also identifies the entry.
    pub time: i64,
    pub path: Option<PathBuf>,
    pub url: Option<String>,
    pub deletion_url: Option<String>,
    pub width: u32,
    pub height: u32,
    pub window: String,
}

pub struct History {
    file: PathBuf,
    entries: Vec<Entry>,
}

impl History {
    /// Loads the history, skipping lines damaged by a crash or disk error.
    pub fn load(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let entries = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        Self { file: file.to_owned(), entries }
    }

    /// Oldest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Records an entry and returns its (possibly adjusted, unique) time.
    pub fn add(&mut self, mut entry: Entry) -> Result<i64> {
        if let Some(last) = self.entries.last() {
            entry.time = entry.time.max(last.time + 1);
        }
        let line = serde_json::to_string(&entry)? + "\n";
        let time = entry.time;
        self.entries.push(entry);
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::OpenOptions::new().create(true).append(true).open(&self.file)?.write_all(line.as_bytes())?;
        Ok(time)
    }

    pub fn set_url(&mut self, time: i64, url: String, deletion_url: Option<String>) -> Result<()> {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.time == time) {
            entry.url = Some(url);
            entry.deletion_url = deletion_url;
            self.rewrite()?;
        }
        Ok(())
    }

    /// Forgets an entry; the image itself stays on disk.
    pub fn remove(&mut self, time: i64) -> Result<()> {
        self.entries.retain(|e| e.time != time);
        self.rewrite()
    }

    fn rewrite(&self) -> Result<()> {
        let mut text = String::new();
        for entry in &self.entries {
            text += &serde_json::to_string(entry)?;
            text.push('\n');
        }
        crate::config::write_private(&self.file, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_updates_and_removals() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data/history.jsonl");
        let mut history = History::load(&file);
        let a = history.add(Entry { time: 10, width: 1, ..Entry::default() }).unwrap();
        let b = history.add(Entry { time: 10, width: 2, ..Entry::default() }).unwrap();
        assert_ne!(a, b, "times identify entries, so they must be unique");
        history.set_url(b, "https://img.example/b".into(), None).unwrap();
        history.remove(a).unwrap();

        let reloaded = History::load(&file);
        assert_eq!(reloaded.entries().len(), 1);
        assert_eq!(reloaded.entries()[0].url.as_deref(), Some("https://img.example/b"));
    }

    #[test]
    fn damaged_lines_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.jsonl");
        std::fs::write(&file, "{\"time\":1}\n{\"time\":\n{\"time\":3}\n").unwrap();
        let times: Vec<i64> = History::load(&file).entries().iter().map(|e| e.time).collect();
        assert_eq!(times, [1, 3]);
    }
}
