//! Image effects for files that exist already, one after the other.

use crate::config::Settings;
use crate::naming::{self, Context};
use crate::output::{self, Format};
use crate::preset::Preset;
use anyhow::{Context as _, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Shared with whoever shows how far it is.
#[derive(Default)]
pub struct Progress {
    done: AtomicUsize,
    stopped: AtomicBool,
}

impl Progress {
    /// How many files it is through with, also if something went wrong.
    pub fn done(&self) -> usize {
        self.done.load(Ordering::Relaxed)
    }

    /// Ends it after the current file.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

pub struct Batch {
    pub files: Vec<PathBuf>,
    pub preset: Preset,
    /// Where the results go. Without it, into a folder next to each file, which has the
    /// name of the effects.
    pub folder: Option<PathBuf>,
    /// For the compression and the time zone.
    pub settings: Settings,
}

impl Batch {
    /// Calls `each` with every file and where its result is. Files are never changed.
    pub fn run(&self, progress: &Progress, mut each: impl FnMut(&Path, Result<PathBuf>)) {
        for (index, file) in self.files.iter().enumerate() {
            if progress.is_stopped() {
                return;
            }
            each(file, self.apply(file, index as u64 + 1));
            progress.done.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// `number` can be written on the picture.
    fn apply(&self, file: &Path, number: u64) -> Result<PathBuf> {
        let bytes = std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
        let image = output::decode(&bytes)?;
        drop(bytes);
        let now = Context::now(image.width(), image.height(), self.settings.general.zone());
        let image = self.preset.apply(&image, &Context { counter: number, ..now })?;
        // What cannot be written, such as a GIF, becomes a PNG.
        let (format, ext) = match (Format::from_path(file), file.extension()) {
            (Some(format), Some(ext)) => (format, ext.to_string_lossy().into_owned()),
            _ => (Format::Png, Format::Png.extension().to_owned()),
        };
        let bytes = output::encode(&image, format, &self.settings.output.compression)?;
        let beside = || file.parent().unwrap_or(Path::new("")).join(naming::safe(&self.preset.name));
        let folder = self.folder.clone().unwrap_or_else(beside);
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        output::save_unique(&folder, &stem, &ext, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::{Border, Effect};
    use crate::RgbaImage;

    fn framed(files: Vec<PathBuf>, name: &str) -> Batch {
        let steps = vec![Effect::Border(Border { width: 3, color: [9, 8, 7], follow: false })];
        Batch { files, preset: Preset { name: name.into(), steps }, folder: None, settings: Settings::default() }
    }

    fn write(path: &Path, format: Format) {
        let image = RgbaImage::from_pixel(20, 10, output::rgb(200, 100, 50));
        std::fs::write(path, output::encode(&image, format, &Default::default()).unwrap()).unwrap();
    }

    fn results(batch: &Batch) -> Vec<Result<PathBuf>> {
        let mut results = Vec::new();
        batch.run(&Progress::default(), |_, result| results.push(result));
        results
    }

    #[test]
    fn results_are_put_aside_with_the_name_and_format_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let [png, jpeg] = ["a.png", "Photo.JPEG"].map(|name| dir.path().join(name));
        write(&png, Format::Png);
        write(&jpeg, Format::Jpeg);
        let before = std::fs::read(&png).unwrap();
        let batch = framed(vec![png.clone(), jpeg], "Web: large");
        let saved: Vec<_> = results(&batch).into_iter().map(Result::unwrap).collect();
        let folder = dir.path().join("Web_ large");
        assert_eq!(saved, [folder.join("a.png"), folder.join("Photo.JPEG")]);
        for path in &saved {
            assert_eq!(output::decode(&std::fs::read(path).unwrap()).unwrap().dimensions(), (26, 16));
        }
        assert!(std::fs::read(&saved[1]).unwrap().starts_with(&[0xFF, 0xD8]));
        assert_eq!(std::fs::read(&png).unwrap(), before);
        // Another time, nothing is replaced.
        assert_eq!(results(&batch)[0].as_ref().unwrap(), &folder.join("a (2).png"));
        let elsewhere = Batch { folder: Some(dir.path().join("out/here")), ..batch };
        assert_eq!(results(&elsewhere)[0].as_ref().unwrap(), &dir.path().join("out/here/a.png"));
    }

    #[test]
    fn it_goes_on_after_files_that_do_not_work() {
        let dir = tempfile::tempdir().unwrap();
        let [text, gone, good] = ["notes.png", "gone.png", "b.bmp"].map(|name| dir.path().join(name));
        std::fs::write(&text, "not a picture").unwrap();
        write(&good, Format::Bmp);
        let results = results(&framed(vec![text, gone, good], "Web"));
        assert_eq!(results.iter().map(Result::is_ok).collect::<Vec<_>>(), [false, false, true]);
        assert_eq!(std::fs::read_dir(dir.path().join("Web")).unwrap().count(), 1);
    }

    #[test]
    fn it_can_be_stopped_between_two_files() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<_> = (0..4).map(|i| dir.path().join(format!("{i}.png"))).collect();
        files.iter().for_each(|file| write(file, Format::Png));
        let progress = Progress::default();
        let mut count = 0;
        framed(files, "Web").run(&progress, |_, _| {
            count += 1;
            if count == 2 {
                progress.stop();
            }
        });
        assert_eq!((count, progress.done()), (2, 2));
    }
}
