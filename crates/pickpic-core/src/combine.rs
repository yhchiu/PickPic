//! Joins several pictures into one.

use crate::effects::{premultiply, unpremultiply};
use crate::i18n::{fmt, tr, Key};
use crate::output;
use crate::preset::{resize, MOST_PIXELS};
use crate::Rect;
use anyhow::{ensure, Context as _, Result};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Where pictures go that are smaller than others in the same row or column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    /// To the left or the top.
    #[default]
    Start,
    Middle,
    End,
}

impl Align {
    pub const ALL: [Align; 3] = [Align::Start, Align::Middle, Align::End];

    pub fn label(self, across: bool) -> &'static str {
        match (self, across) {
            (Align::Start, false) => tr(Key::CombineAlignLeft),
            (Align::Start, true) => tr(Key::CombineAlignTop),
            (Align::Middle, _) => tr(Key::CombineAlignMiddle),
            (Align::End, false) => tr(Key::CombineAlignRight),
            (Align::End, true) => tr(Key::CombineAlignBottom),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Combine {
    /// Side by side, rather than one below the other.
    pub across: bool,
    pub align: Align,
    pub gap: u32,
    /// What is seen where there is no picture; nothing leaves it transparent.
    pub background: Option<[u8; 3]>,
    /// Enlarges the smaller ones: to the same width if they are below each other, to
    /// the same height if they are side by side.
    pub same_size: bool,
    /// Number of pictures after which another row or column begins; 0 for just one.
    pub per_line: u32,
}

/// The size of the result, and where each picture goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub size: (u32, u32),
    pub places: Vec<Rect>,
}

impl Combine {
    pub const WIDEST_GAP: u32 = 500;

    pub fn layout(&self, sizes: &[(u32, u32)]) -> Result<Layout> {
        // Thought of as rows. For columns, both directions change places.
        let turned = |(a, b): (u64, u64)| if self.across { (a, b) } else { (b, a) };
        let mut sizes: Vec<_> = sizes.iter().map(|(w, h)| turned(((*w).max(1).into(), (*h).max(1).into()))).collect();
        if self.same_size {
            let most = sizes.iter().map(|(_, height)| *height).max().unwrap_or_default();
            for (width, height) in &mut sizes {
                *width = ((*width * most + *height / 2) / *height).max(1);
                *height = most;
            }
        }
        let gap: u64 = self.gap.min(Self::WIDEST_GAP).into();
        let per_line = if self.per_line == 0 { usize::MAX } else { self.per_line as usize };
        let (mut places, mut whole, mut top) = (Vec::new(), (0, 0), 0);
        for line in sizes.chunks(per_line) {
            let tallest = line.iter().map(|(_, height)| *height).max().unwrap_or_default();
            let mut left = 0;
            for (width, height) in line {
                let down = match self.align {
                    Align::Start => 0,
                    Align::Middle => (tallest - height) / 2,
                    Align::End => tallest - height,
                };
                places.push((turned((left, top + down)), turned((*width, *height))));
                whole = (whole.0.max(left + width), top + tallest);
                left += width + gap;
            }
            top += tallest + gap;
        }
        let (w, h) = turned(whole);
        let small = w.checked_mul(h).is_some_and(|pixels| pixels <= MOST_PIXELS) && w.max(h) <= i32::MAX as u64;
        ensure!(small, "{}", fmt::combine_too_large(w, h));
        // Everything is inside of it.
        let places = places.into_iter().map(|((x, y), (w, h))| Rect::new(x as i32, y as i32, w as u32, h as u32));
        Ok(Layout { size: (w as u32, h as u32), places: places.collect() })
    }

    /// Never holds more than one of the pictures besides the result. `go_on` is asked
    /// before each of them.
    pub fn files<P: AsRef<Path>>(&self, files: &[P], mut go_on: impl FnMut() -> bool) -> Result<RgbaImage> {
        ensure!(!files.is_empty(), "{}", tr(Key::CombineNoPictures));
        let named = |file: &P| file.as_ref().display().to_string();
        let size = |file: &P| output::size_of(file.as_ref()).with_context(|| named(file));
        let Layout { size: (w, h), places } = self.layout(&files.iter().map(size).collect::<Result<Vec<_>>>()?)?;
        let [r, g, b, a] = self.background.map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
        let mut canvas = RgbaImage::from_pixel(w, h, Rgba([r, g, b, a]));
        for (file, place) in files.iter().zip(places) {
            ensure!(go_on(), "{}", tr(Key::CombineStopped));
            let bytes = std::fs::read(file).with_context(|| named(file))?;
            let mut image = output::decode(&bytes).with_context(|| named(file))?;
            drop(bytes);
            premultiply(&mut image);
            draw(&mut canvas, &resize(image, place.w, place.h), place.x as u32, place.y as u32);
        }
        unpremultiply(&mut canvas);
        Ok(canvas)
    }
}

/// Both have premultiplied colours, and the picture is inside the canvas.
fn draw(canvas: &mut RgbaImage, image: &RgbaImage, x: u32, y: u32) {
    let row = canvas.width() as usize * 4;
    let below = canvas.chunks_exact_mut(row).skip(y as usize);
    for (from, to) in image.chunks_exact(image.width() as usize * 4).zip(below) {
        let to = &mut to[x as usize * 4..][..from.len()];
        for (from, to) in from.as_chunks::<4>().0.iter().zip(to.as_chunks_mut::<4>().0) {
            let left = 255 - from[3] as u32;
            // What was transparent and has a colour nevertheless must not exceed the limit.
            (0..4).for_each(|c| to[c] = from[c].saturating_add(((to[c] as u32 * left + 127) / 255) as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::{Compression, Format};

    type Places = Vec<(i32, i32, u32, u32)>;

    fn places(options: Combine, sizes: &[(u32, u32)]) -> ((u32, u32), Places) {
        let layout = options.layout(sizes).unwrap();
        (layout.size, layout.places.iter().map(|r| (r.x, r.y, r.w, r.h)).collect())
    }

    #[test]
    fn pictures_go_below_each_other_or_side_by_side() {
        let sizes = [(100, 50), (40, 30)];
        let down = Combine { gap: 10, ..Combine::default() };
        assert_eq!(places(down.clone(), &sizes), ((100, 90), vec![(0, 0, 100, 50), (0, 60, 40, 30)]));
        let middle = Combine { align: Align::Middle, ..down.clone() };
        assert_eq!(places(middle, &sizes).1[1], (30, 60, 40, 30));
        let end = Combine { align: Align::End, across: true, ..down.clone() };
        assert_eq!(places(end, &sizes), ((150, 50), vec![(0, 0, 100, 50), (110, 20, 40, 30)]));
        assert_eq!(places(down, &[(7, 8)]), ((7, 8), vec![(0, 0, 7, 8)]));
    }

    #[test]
    fn they_can_get_the_same_size() {
        let same = Combine { same_size: true, ..Combine::default() };
        assert_eq!(places(same.clone(), &[(100, 50), (40, 30)]), ((100, 125), vec![(0, 0, 100, 50), (0, 50, 100, 75)]));
        let across = Combine { across: true, ..same };
        assert_eq!(places(across, &[(100, 50), (40, 25)]), ((180, 50), vec![(0, 0, 100, 50), (100, 0, 80, 50)]));
    }

    #[test]
    fn they_can_fill_several_rows_or_columns() {
        let rows = Combine { across: true, per_line: 2, gap: 5, ..Combine::default() };
        let sizes = [(10, 10), (20, 30), (50, 10)];
        assert_eq!(places(rows.clone(), &sizes), ((50, 45), vec![(0, 0, 10, 10), (15, 0, 20, 30), (0, 35, 50, 10)]));
        let columns = Combine { across: false, ..rows };
        assert_eq!(places(columns, &sizes), ((75, 45), vec![(0, 0, 10, 10), (0, 15, 20, 30), (25, 0, 50, 10)]));
    }

    #[test]
    fn what_would_be_too_large_is_refused() {
        let options = Combine::default();
        assert!(options.layout(&[(10_000, 5_000); 2]).is_ok());
        assert!(options.layout(&[(10_000, 5_001); 2]).is_err());
        assert!(options.layout(&[(u32::MAX, u32::MAX); 3]).is_err());
        let same = Combine { same_size: true, ..options };
        assert!(same.layout(&[(1, u32::MAX), (u32::MAX, 1)]).is_err());
    }

    #[test]
    fn files_become_one_picture() {
        let dir = tempfile::tempdir().unwrap();
        let save = |name: &str, w, h, color| {
            let path = dir.path().join(name);
            let image = RgbaImage::from_pixel(w, h, Rgba(color));
            std::fs::write(&path, output::encode(&image, Format::Png, &Compression::default()).unwrap()).unwrap();
            path
        };
        let files = [save("a.png", 4, 2, [255, 0, 0, 255]), save("b.png", 2, 2, [0, 0, 255, 128])];
        let options = Combine { gap: 1, ..Combine::default() };
        let clear = options.files(&files, || true).unwrap();
        assert_eq!(clear.dimensions(), (4, 5));
        assert_eq!(clear.get_pixel(3, 1).0, [255, 0, 0, 255]);
        assert_eq!((clear.get_pixel(0, 2).0[3], clear.get_pixel(3, 4).0[3]), (0, 0));
        assert_eq!(clear.get_pixel(1, 3).0, [0, 0, 255, 128]);
        let white = Combine { background: Some([255; 3]), same_size: true, ..options };
        let filled = white.files(&files, || true).unwrap();
        assert_eq!((filled.dimensions(), filled.get_pixel(0, 2).0), ((4, 7), [255; 4]));
        let [r, g, b, a] = filled.get_pixel(3, 6).0;
        assert!(r == g && (126..=128).contains(&r) && b == 255 && a == 255, "{r} {g} {b} {a}");
        assert!(white.files(&files, || false).is_err());
        assert!(white.files(&[dir.path().join("none.png")], || true).unwrap_err().to_string().contains("none.png"));
        assert!(white.files::<&Path>(&[], || true).is_err());
    }
}
