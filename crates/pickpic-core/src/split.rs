//! Cuts a picture into several.

use crate::i18n::t;
use crate::output::{self, Compression};
use crate::Rect;
use anyhow::{ensure, Context as _, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Split {
    /// Pieces of a certain size, rather than a certain number of them.
    pub by_size: bool,
    pub columns: u32,
    pub rows: u32,
    /// In pixels, 0 for all there is. The last pieces may be smaller.
    pub width: u32,
    pub height: u32,
}

impl Default for Split {
    fn default() -> Self {
        Self { by_size: false, columns: 1, rows: 2, width: 0, height: 1000 }
    }
}

/// Where each part begins, and the end of the last one.
fn cuts(length: u32, by_size: bool, count: u32, size: u32) -> Vec<u32> {
    let (count, size) = (count.clamp(1, length) as u64, if size == 0 { length } else { size.min(length) });
    if by_size {
        (0..length).step_by(size as usize).chain([length]).collect()
    } else {
        // What cannot be shared equally is spread over all of them.
        (0..=count).map(|n| (n * length as u64 / count) as u32).collect()
    }
}

impl Split {
    pub const MOST: usize = 1000;

    /// Columns and rows; there is nothing to do if both are 1.
    pub fn grid(&self, (w, h): (u32, u32)) -> (Vec<u32>, Vec<u32>) {
        let (w, h) = (w.max(1), h.max(1));
        (cuts(w, self.by_size, self.columns, self.width), cuts(h, self.by_size, self.rows, self.height))
    }

    /// From left to right and from top to bottom.
    pub fn pieces(&self, size: (u32, u32)) -> Result<Vec<Rect>> {
        let (columns, rows) = self.grid(size);
        let count = (columns.len() - 1) * (rows.len() - 1);
        ensure!(count > 1, "{}", t("That is the whole picture", "這樣只有一張，不需要分割"));
        ensure!(count <= Self::MOST, "{} ({count})", t("Those are too many pictures", "張數太多"));
        let row = |y: &[u32]| {
            let y = (y[0], y[1] - y[0]);
            columns.windows(2).map(move |x| Rect::new(x[0] as i32, y.0 as i32, x[1] - x[0], y.1)).collect::<Vec<_>>()
        };
        Ok(rows.windows(2).flat_map(row).collect())
    }

    /// Saves the pieces to `folder`, or else to a new one beside the file that is named
    /// like it. Calls `each` with every one of them; it ends early if that returns `false`.
    pub fn file(
        &self,
        file: &Path,
        folder: Option<&Path>,
        compression: &Compression,
        mut each: impl FnMut(&Path) -> bool,
    ) -> Result<PathBuf> {
        let bytes = std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
        let image = output::decode(&bytes)?;
        drop(bytes);
        let pieces = self.pieces(image.dimensions())?;
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let folder = match folder {
            Some(folder) => folder.to_owned(),
            None => output::free_path(file.parent().unwrap_or(Path::new("")), &stem, ""),
        };
        let (format, ext) = output::format_like(file);
        // They are listed in the right order then.
        let digits = pieces.len().to_string().len();
        for (index, piece) in pieces.iter().enumerate() {
            let part = output::crop(&image, piece.x as u32, piece.y as u32, piece.w, piece.h);
            let bytes = output::encode(&part, format, compression)?;
            let name = format!("{stem}-{:0digits$}", index + 1);
            if !each(&output::save_unique(&folder, &name, &ext, &bytes)?) {
                break;
            }
        }
        Ok(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::Format;
    use crate::RgbaImage;

    fn into(columns: u32, rows: u32) -> Split {
        Split { columns, rows, ..Split::default() }
    }

    fn of_size(width: u32, height: u32) -> Split {
        Split { by_size: true, width, height, ..Split::default() }
    }

    #[test]
    fn a_number_of_pieces_shares_the_picture_equally() {
        let pieces = into(3, 2).pieces((100, 50)).unwrap();
        let expected = [(0, 0, 33, 25), (33, 0, 33, 25), (66, 0, 34, 25), (0, 25, 33, 25), (33, 25, 33, 25)];
        assert_eq!(pieces[..5], expected.map(|(x, y, w, h)| Rect::new(x, y, w, h)));
        assert_eq!(pieces.len(), 6);
        for (columns, w) in [(7, 1000), (999, 1000), (3, 3)] {
            let widths: Vec<u32> = into(columns, 1).pieces((w, 9)).unwrap().iter().map(|piece| piece.w).collect();
            assert_eq!((widths.len() as u32, widths.iter().sum::<u32>()), (columns, w));
            assert!(widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1, "{widths:?}");
        }
        // There are no pieces without pixels.
        assert_eq!(into(50, 1).pieces((3, 9)).unwrap().len(), 3);
    }

    #[test]
    fn pieces_of_a_size_leave_a_smaller_rest() {
        let heights = |height, h| -> Vec<u32> {
            of_size(0, height).pieces((80, h)).unwrap().iter().map(|piece| piece.h).collect()
        };
        assert_eq!(heights(1000, 2500), [1000, 1000, 500]);
        assert_eq!(heights(1000, 2000), [1000, 1000]);
        assert_eq!(of_size(50, 40).pieces((80, 80)).unwrap().len(), 4);
    }

    #[test]
    fn there_must_be_something_to_cut_but_not_too_much() {
        for whole in [into(1, 1), into(0, 0), of_size(0, 0), of_size(100, 900)] {
            assert!(whole.pieces((100, 100)).is_err(), "{whole:?}");
        }
        assert!(into(100, 11).pieces((500, 500)).is_err());
        assert!(of_size(1, 1).pieces((500, 500)).is_err());
        assert_eq!(into(100, 10).pieces((500, 500)).unwrap().len(), Split::MOST);
    }

    #[test]
    fn pieces_are_numbered_files_in_a_new_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long page.PNG");
        let image = RgbaImage::from_fn(40, 120, |x, y| output::rgb(x as u8, y as u8, 7));
        std::fs::write(&path, output::encode(&image, Format::Png, &Compression::default()).unwrap()).unwrap();
        let mut saved = Vec::new();
        let mut run = |split: &Split, folder: Option<&Path>, most: usize| {
            saved.clear();
            let folder = split.file(&path, folder, &Compression::default(), |file| {
                saved.push(file.to_owned());
                saved.len() < most
            });
            (folder, saved.clone())
        };
        let (folder, files) = run(&into(1, 12), None, usize::MAX);
        let folder = folder.unwrap();
        assert_eq!(folder, dir.path().join("long page"));
        assert_eq!((files.len(), &files[0]), (12, &folder.join("long page-01.PNG")));
        assert_eq!(files[11], folder.join("long page-12.PNG"));
        let last = output::decode(&std::fs::read(&files[11]).unwrap()).unwrap();
        assert_eq!(last, output::crop(&image, 0, 110, 40, 10));
        // Another time, they are not mixed with the ones from before.
        assert_eq!(run(&into(2, 1), None, usize::MAX).0.unwrap(), dir.path().join("long page (2)"));
        let elsewhere = dir.path().join("a/b");
        let (_, files) = run(&into(2, 2), Some(&elsewhere), 3);
        assert_eq!(files.last().unwrap(), &elsewhere.join("long page-3.PNG"), "it can be stopped");
        assert!(run(&into(1, 1), None, 1).0.is_err());
        assert!(!dir.path().join("long page (3)").exists(), "nothing is left behind if there is nothing to do");
    }
}
