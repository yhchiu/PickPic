//! Joins the frames of a scrolling capture into one tall image.

use image::RgbaImage;
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The view did not move: the end of the page was reached.
    End,
    /// New rows were appended.
    Added(u32),
    /// The frames have nothing in common; the frame was not used.
    NoMatch,
}

pub struct Stitcher {
    width: u32,
    pixels: Vec<u8>,
    previous: RgbaImage,
    hashes: Vec<u64>,
    /// Rows at the bottom that stay put while the page scrolls. They are left
    /// out of `pixels` and added once at the end.
    footer: usize,
}

impl Stitcher {
    pub fn new(first: RgbaImage) -> Self {
        Self {
            width: first.width(),
            pixels: first.as_raw().clone(),
            hashes: row_hashes(&first),
            previous: first,
            footer: 0,
        }
    }

    pub fn push(&mut self, frame: RgbaImage) -> Step {
        assert_eq!(frame.dimensions(), self.previous.dimensions());
        let hashes = row_hashes(&frame);
        let height = hashes.len();
        let same = |y: &usize| self.hashes[*y] == hashes[*y];
        let header = (0..height).take_while(same).count();
        if header == height {
            return Step::End;
        }
        let footer = (0..height).rev().take_while(same).count();
        let Some(shift) = find_shift(&self.hashes[header..height - footer], &hashes[header..height - footer]) else {
            return Step::NoMatch;
        };

        let stride = self.width as usize * 4;
        // The first pair decides where the footer starts. Later pairs may show
        // that part of it was scrolling content that merely looked identical.
        let first_pair = self.pixels.len() == height * stride && self.footer == 0;
        let new_footer = if first_pair { footer } else { footer.min(self.footer) };
        if first_pair {
            self.pixels.truncate((height - new_footer) * stride);
        } else if new_footer < self.footer {
            let rows = (height - self.footer) * stride..(height - new_footer) * stride;
            self.pixels.extend_from_slice(&self.previous.as_raw()[rows]);
        }
        self.footer = new_footer;

        let end = height - self.footer;
        self.pixels.extend_from_slice(&frame.as_raw()[(end - shift) * stride..end * stride]);
        self.previous = frame;
        self.hashes = hashes;
        Step::Added(shift as u32)
    }

    pub fn height(&self) -> u32 {
        (self.pixels.len() / (self.width as usize * 4) + self.footer) as u32
    }

    pub fn finish(mut self) -> RgbaImage {
        let stride = self.width as usize * 4;
        let raw = self.previous.as_raw();
        self.pixels.extend_from_slice(&raw[raw.len() - self.footer * stride..]);
        let height = (self.pixels.len() / stride) as u32;
        RgbaImage::from_raw(self.width, height, self.pixels).expect("rows are complete")
    }
}

/// One hash per row, ignoring the right edge where a scroll bar would move.
fn row_hashes(image: &RgbaImage) -> Vec<u64> {
    let width = image.width() as usize;
    let ignored = if width > 200 { 24 } else { 0 };
    image
        .as_raw()
        .chunks_exact(width * 4)
        .map(|row| {
            let mut hasher = DefaultHasher::new();
            row[..(width - ignored) * 4].hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

/// How many rows `after` has scrolled relative to `before`. Rows equal to their
/// neighbour (blank space) match anywhere, so only distinctive rows count.
fn find_shift(before: &[u64], after: &[u64]) -> Option<usize> {
    let n = before.len();
    let mut best = (0, 0);
    for shift in 1..n {
        let (mut matched, mut distinctive) = (0, 0);
        for y in 0..n - shift {
            if y > 0 && after[y] == after[y - 1] {
                continue;
            }
            distinctive += 1;
            matched += (before[y + shift] == after[y]) as usize;
        }
        // Tolerate a few differing rows: blinking carets, hover effects.
        if matched >= 3 && matched * 10 >= distinctive * 8 && matched > best.0 {
            best = (matched, shift);
        }
    }
    (best.0 > 0).then_some(best.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{imageops, Rgba};

    const W: u32 = 300;
    const VIEW: u32 = 200;

    /// A page whose text-like rows are distinct, separated by blank gaps.
    fn page(height: u32) -> RgbaImage {
        RgbaImage::from_fn(W, height, |x, y| {
            let v = if y % 20 < 8 { ((x * 7) ^ (y * 131) ^ (y * y)) as u8 } else { 250 };
            Rgba([v, v, v, 255])
        })
    }

    fn view(page: &RgbaImage, top: u32, header: u32, footer: u32) -> RgbaImage {
        let mut out = imageops::crop_imm(page, 0, top, W, VIEW).to_image();
        for y in (0..header).chain(VIEW - footer..VIEW) {
            for x in 0..W {
                out.put_pixel(x, y, Rgba([x as u8, y as u8, 99, 255]));
            }
        }
        out
    }

    #[test]
    fn rebuilds_a_page_from_uneven_scrolls() {
        let page = page(700);
        let mut stitcher = Stitcher::new(view(&page, 0, 0, 0));
        for (top, step) in [(90, 90), (210, 120), (333, 123), (500, 167)] {
            assert_eq!(stitcher.push(view(&page, top, 0, 0)), Step::Added(step));
        }
        assert_eq!(stitcher.push(view(&page, 500, 0, 0)), Step::End);
        assert_eq!(stitcher.height(), 700);
        assert!(stitcher.finish() == page);
    }

    #[test]
    fn sticky_header_and_footer_appear_once() {
        let page = page(500);
        let mut stitcher = Stitcher::new(view(&page, 0, 30, 25));
        for top in [100, 200, 300] {
            assert_eq!(stitcher.push(view(&page, top, 30, 25)), Step::Added(100));
        }
        let out = stitcher.finish();
        assert_eq!(out.height(), 500);
        for y in 30..475 {
            assert_eq!(out.get_pixel(40, y), page.get_pixel(40, y), "row {y}");
        }
        assert_eq!(out.get_pixel(40, 499), &Rgba([40, 199, 99, 255]));
    }

    #[test]
    fn unrelated_frames_are_rejected() {
        let page = page(900);
        let mut stitcher = Stitcher::new(view(&page, 0, 0, 0));
        assert_eq!(stitcher.push(view(&page, 640, 0, 0)), Step::NoMatch);
        assert_eq!(stitcher.finish().height(), VIEW);
    }

    #[test]
    fn moving_scroll_bar_is_ignored() {
        let page = page(400);
        let bar = |mut image: RgbaImage, at: u32| {
            for y in at..at + 40 {
                for x in W - 12..W {
                    image.put_pixel(x, y, Rgba([1, 2, 3, 255]));
                }
            }
            image
        };
        let mut stitcher = Stitcher::new(bar(view(&page, 0, 0, 0), 0));
        assert_eq!(stitcher.push(bar(view(&page, 100, 0, 0), 60)), Step::Added(100));
    }
}
