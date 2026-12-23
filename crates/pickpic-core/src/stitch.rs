//! Joins the frames of a scrolling capture into one tall image.
//!
//! Real pages rarely move as a whole: bars and menus stay in place, adverts are
//! animated, pictures arrive late. Frames are therefore compared in small cells,
//! and the cells that did move vote on how far the page has scrolled.

use image::RgbaImage;
use std::collections::HashMap;

/// Width of a cell in pixels. Cells are one pixel high.
const CELL: usize = 32;
/// Taller images are refused by common formats and programs (JPEG: 65535).
const MAX_HEIGHT: usize = 65_000;
const MAX_BYTES: usize = if cfg!(target_pointer_width = "64") { 1 << 30 } else { 384 << 20 };

/// How the content moved from one frame to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Still,
    /// Rows the page went up; negative when it came down.
    Moved(i32),
    /// The frames have nothing in common.
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The view did not move: perhaps the end of the page.
    Still,
    /// The view is this many rows further down.
    Added(u32),
    /// The view is above the last frame that was used.
    Behind,
    /// The frames have nothing in common; the frame was not used.
    NoMatch,
}

/// A picture of the region with what is needed to compare it to others.
pub struct Frame {
    image: RgbaImage,
    columns: usize,
    /// One hash per cell, row by row.
    cells: Vec<u64>,
    /// Cells that change by themselves. Adverts and videos move too, but that
    /// says nothing about the page.
    restless: Vec<bool>,
    /// What was restless in the frame before. Kept apart so that an animation
    /// scrolling with the page does not leave an ever longer trail.
    inherited: Vec<bool>,
    /// Cells that changed once while the view was at rest. That may still be the
    /// program drawing its window bit by bit; the second time they are restless.
    touched: Vec<bool>,
}

impl Frame {
    pub fn new(image: RgbaImage) -> Self {
        let width = image.width() as usize;
        // A narrow remainder joins the last cell.
        let columns = (width / CELL).max(1);
        let mut cells = Vec::with_capacity(columns * image.height() as usize);
        for row in image.as_raw().chunks_exact(width * 4) {
            for c in 0..columns {
                let end = if c + 1 == columns { width } else { (c + 1) * CELL };
                cells.push(hash(&row[c * CELL * 4..end * 4]));
            }
        }
        let restless = vec![false; cells.len()];
        Self { image, columns, cells, inherited: restless.clone(), touched: restless.clone(), restless }
    }

    fn height(&self) -> usize {
        self.image.height() as usize
    }

    fn cell(&self, y: usize, c: usize) -> u64 {
        self.cells[y * self.columns + c]
    }

    /// Blank areas and vertical lines look the same one row further down, so
    /// they say nothing about movement.
    fn distinctive(&self, y: usize, c: usize) -> bool {
        y > 0 && self.cell(y, c) != self.cell(y - 1, c)
    }

    /// Takes over what is known to be restless in `other`.
    pub fn inherit(&mut self, other: &Frame) {
        self.inherited.clone_from(&other.restless);
    }

    /// Whether the view has not moved since `earlier`. What keeps changing
    /// nonetheless is then known to be restless.
    pub fn rests_after(&mut self, earlier: &Frame) -> bool {
        let rests = earlier.motion_to(self) == Motion::Still;
        if rests {
            self.note_changes(earlier);
        }
        rests
    }

    /// Adds what changed since `earlier`, a frame of the same resting view.
    fn note_changes(&mut self, earlier: &Frame) {
        for i in 0..self.cells.len() {
            let (y, c) = (i / self.columns, i % self.columns);
            // Something that appears or vanishes is being drawn.
            let changed = self.cells[i] != earlier.cells[i] && self.distinctive(y, c) && earlier.distinctive(y, c);
            self.restless[i] |= earlier.restless[i] || (changed && earlier.touched[i]);
            self.touched[i] = changed || earlier.touched[i];
        }
    }

    /// How the view as a whole moved. Something small that moves by itself, such
    /// as a news ticker, does not count.
    fn motion_to(&self, next: &Frame) -> Motion {
        self.motion(next, None, false)
    }

    /// Like [`Self::motion_to`] after an attempt to scroll: also notices when
    /// little seems to move, because the rows of a table look alike.
    pub fn motion_after_scroll(&self, next: &Frame, expected: Option<u32>) -> Motion {
        self.motion(next, expected, true)
    }

    /// `expected` is how far the page should have gone down. It decides between
    /// places that look alike, as the rows of a table do.
    fn motion(&self, next: &Frame, expected: Option<u32>, scrolled: bool) -> Motion {
        let (height, columns) = (self.height(), self.columns);
        let changed = |y: usize, c: usize| self.cell(y, c) != next.cell(y, c);
        let restless = |y: usize, c: usize| {
            let i = y * columns + c;
            [&self.restless, &self.inherited, &next.restless, &next.inherited].iter().any(|cells| cells[i])
        };
        let mut still = 0usize;
        // Cells whose content is gone, with nothing in its place.
        let mut gone = 0usize;
        // How many cells of each row have moved.
        let mut moved = vec![0usize; height];
        let mut votes = vec![0usize; 2 * height];
        for c in 0..columns {
            let mut rows: HashMap<u64, Vec<u32>> = HashMap::new();
            for y in (0..height).filter(|y| changed(*y, c) && self.distinctive(*y, c)) {
                rows.entry(self.cell(y, c)).or_default().push(y as u32);
            }
            for y in 1..height {
                if restless(y, c) {
                    continue;
                } else if !changed(y, c) {
                    still += next.distinctive(y, c) as usize;
                } else if next.distinctive(y, c) {
                    moved[y] += 1;
                    // What repeats all over the page fits everywhere.
                    let found = rows.get(&next.cell(y, c)).filter(|found| found.len() <= 24);
                    for before in found.into_iter().flatten() {
                        votes[*before as usize + height - y] += 1;
                    }
                } else {
                    gone += self.distinctive(y, c) as usize;
                }
            }
        }
        let total: usize = moved.iter().sum();
        if total == 0 {
            // A window that turned blank is about to be drawn again.
            return if gone > still { Motion::Lost } else { Motion::Still };
        }
        // `above[y]` is the number of moved cells in the rows before `y`.
        let mut above = vec![0; height + 1];
        for y in 0..height {
            above[y + 1] = above[y] + moved[y];
        }
        // With little overlap, a repeated line can fit by chance: ask for a sixth.
        let best = (0..votes.len())
            .filter(|at| votes[*at] >= 3 && votes[*at] * 6 >= total)
            .filter_map(|at| {
                let shift = at as i32 - height as i32;
                // Cells that have a counterpart if the page moved this far.
                let (from, to) = ((-shift).max(0) as usize, height - shift.max(0) as usize);
                let comparable = above[to] - above[from];
                let share = votes[at] as f64 / comparable.max(1) as f64;
                // In the right place nearly everything fits, elsewhere there are
                // always some cells that do not, such as the numbers of the rows.
                let likely = match expected {
                    Some(rows) if shift.abs_diff(rows as i32) <= 1 => 2.0,
                    Some(_) if shift < 0 => 0.5,
                    _ => 1.0,
                };
                (share >= 0.25).then(|| (votes[at] as f64 * share.powi(8) * likely, votes[at], share, shift))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            Some((_, votes, _, shift)) if votes * 5 >= still => Motion::Moved(shift),
            Some((_, votes, share, shift)) if scrolled && votes >= 8 && share >= 0.9 => Motion::Moved(shift),
            _ if still >= total.max(gone) => Motion::Still,
            _ => Motion::Lost,
        }
    }

    /// Rows at the top and bottom that stay put while `next` has scrolled.
    fn pinned(&self, next: &Frame) -> Pinned {
        let (height, columns) = (self.height(), self.columns);
        let same = |y: usize, c: usize| self.cell(y, c) == next.cell(y, c);
        let whole = |y: &usize| (0..columns).all(|c| same(*y, c));
        let header = (0..height).take_while(whole).count();
        let footer = (0..height).rev().take_while(whole).count();

        // Buttons floating above the page. A column that stays put over most of
        // its height is a side bar instead; no seam can avoid that.
        let mut floating = footer;
        for c in 0..columns {
            let rows = || (header..height - footer).filter(|y| self.distinctive(*y, c));
            let pinned = rows().filter(|y| same(*y, c)).count();
            if pinned >= 4 && pinned * 2 < rows().count() {
                // A few equal cells are coincidence, a cluster is a thing.
                let lower = rows().filter(|y| same(*y, c) && *y >= height - height / 3).collect::<Vec<_>>();
                if lower.len() >= 4 {
                    floating = floating.max(height - lower[0] + 1);
                }
            }
        }
        Pinned { header, footer, floating }
    }
}

struct Pinned {
    header: usize,
    /// Rows at the bottom that stay put over the full width.
    footer: usize,
    /// The same including things that float above only part of the width.
    floating: usize,
}

pub struct Stitcher {
    width: usize,
    pixels: Vec<u8>,
    previous: Frame,
    /// First row of `previous` that is not in `pixels` yet. Rows are only added
    /// when the next frame shows which of them are pinned.
    start: usize,
}

impl Stitcher {
    pub fn new(first: Frame) -> Self {
        Self { width: first.image.width() as usize, pixels: Vec::new(), previous: first, start: 0 }
    }

    pub fn previous(&self) -> &Frame {
        &self.previous
    }

    /// Adds the view after scrolling by about `expected` rows, if that is known.
    pub fn push(&mut self, frame: Frame, expected: Option<u32>) -> Step {
        assert_eq!(frame.image.dimensions(), self.previous.image.dimensions());
        let shift = match self.previous.motion_after_scroll(&frame, expected) {
            Motion::Still => return Step::Still,
            Motion::Lost => return Step::NoMatch,
            Motion::Moved(rows) if rows <= 0 => return Step::Behind,
            Motion::Moved(rows) => rows as usize,
        };
        let height = frame.height();
        let pinned = self.previous.pinned(&frame);
        // The next frame continues at `seam - shift`, which must lie below its
        // header. Leaving out floating things matters less than that.
        let lowest = height - pinned.footer;
        let seam = (height - pinned.floating).max(pinned.header + shift).min(lowest).max(self.start);
        if seam < shift {
            return Step::NoMatch;
        }
        self.add_rows(seam);
        self.start = seam - shift;
        self.previous = frame;
        Step::Added(shift as u32)
    }

    fn add_rows(&mut self, end: usize) {
        let stride = self.width * 4;
        self.pixels.extend_from_slice(&self.previous.image.as_raw()[self.start * stride..end * stride]);
    }

    pub fn height(&self) -> u32 {
        (self.pixels.len() / (self.width * 4) + self.previous.height() - self.start) as u32
    }

    /// Whether another frame could exceed what can be stored.
    pub fn is_full(&self) -> bool {
        let height = self.height() as usize + self.previous.height();
        height > MAX_HEIGHT || height * self.width * 4 > MAX_BYTES
    }

    pub fn finish(mut self) -> RgbaImage {
        self.add_rows(self.previous.height());
        let height = (self.pixels.len() / (self.width * 4)) as u32;
        RgbaImage::from_raw(self.width as u32, height, self.pixels).expect("rows are complete")
    }
}

/// Fast rather than strong: every frame has millions of pixels.
fn hash(bytes: &[u8]) -> u64 {
    let (words, rest) = bytes.as_chunks::<8>();
    let mix = |h: u64, v: u64| (h.rotate_left(23) ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let h = words.iter().fold(bytes.len() as u64, |h, w| mix(h, u64::from_le_bytes(*w)));
    let h = rest.iter().fold(h, |h, b| mix(h, *b as u64));
    h ^ (h >> 32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{imageops, Rgba};

    const W: u32 = 320;
    const VIEW: u32 = 200;

    /// Lines of made-up text separated by blank gaps; every fifth one is equal.
    fn page(height: u32) -> RgbaImage {
        RgbaImage::from_fn(W, height, |x, y| {
            let (line, row) = (y / 20, y % 20);
            let line = if line % 5 == 0 { 0 } else { line };
            let ink = row < 9 && x < 250 && hash(&[x as u8 / 3, line as u8, (line >> 8) as u8, row as u8]) % 5 < 2;
            let v = if ink { 20 } else { 250 };
            Rgba([v, v, v, 255])
        })
    }

    fn paint(image: &mut RgbaImage, x: std::ops::Range<u32>, y: std::ops::Range<u32>, seed: u32) {
        for (x, y) in y.flat_map(|y| x.clone().map(move |x| (x, y))) {
            image.put_pixel(x, y, Rgba([(x * 5 + seed) as u8, (y * 7) as u8, seed as u8, 255]));
        }
    }

    fn view(page: &RgbaImage, top: u32) -> RgbaImage {
        imageops::crop_imm(page, 0, top, W, VIEW).to_image()
    }

    /// Scrolls to the given places; `decorate` adds what a browser would.
    fn stitch(page: &RgbaImage, tops: &[u32], decorate: impl Fn(&mut RgbaImage, u32)) -> RgbaImage {
        let shot = |top: u32| {
            let mut image = view(page, top);
            decorate(&mut image, top);
            Frame::new(image)
        };
        let mut stitcher = Stitcher::new(shot(tops[0]));
        for pair in tops.windows(2) {
            assert_eq!(stitcher.push(shot(pair[1]), None), Step::Added(pair[1] - pair[0]), "from {}", pair[0]);
        }
        let height = stitcher.height();
        let image = stitcher.finish();
        assert_eq!(image.height(), height);
        image
    }

    fn assert_same(a: &RgbaImage, b: &RgbaImage, x: std::ops::Range<u32>, y: std::ops::Range<u32>) {
        for (x, y) in y.flat_map(|y| x.clone().map(move |x| (x, y))) {
            assert_eq!(a.get_pixel(x, y), b.get_pixel(x, y), "pixel {x},{y}");
        }
    }

    #[test]
    fn rebuilds_a_page_from_uneven_scrolls() {
        let page = page(700);
        assert!(stitch(&page, &[0, 90, 210, 350, 500], |_, _| {}) == page);
    }

    #[test]
    fn reports_the_end_and_going_back() {
        let page = page(700);
        let mut stitcher = Stitcher::new(Frame::new(view(&page, 300)));
        assert_eq!(stitcher.push(Frame::new(view(&page, 300)), None), Step::Still);
        assert_eq!(stitcher.push(Frame::new(view(&page, 230)), None), Step::Behind);
        assert_eq!(stitcher.push(Frame::new(view(&page, 370)), None), Step::Added(70));
        assert_eq!(stitcher.height(), VIEW + 70);
    }

    #[test]
    fn sticky_header_and_footer_appear_once() {
        let page = page(500);
        let out = stitch(&page, &[0, 100, 200, 300], |image, _| {
            paint(image, 0..W, 0..30, 1);
            paint(image, 0..W, VIEW - 25..VIEW, 2);
        });
        assert_eq!(out.height(), 500);
        assert_same(&out, &page, 0..W, 30..475);
        assert_eq!(out.get_pixel(40, 499)[2], 2);
    }

    #[test]
    fn side_bar_and_animation_do_not_prevent_a_match() {
        let page = page(900);
        let out = stitch(&page, &[0, 80, 190, 300, 420, 500, 600, 700], |image, top| {
            paint(image, 0..70, 0..VIEW, 3);
            paint(image, 260..W, 20..160, top + 7);
        });
        assert_eq!(out.height(), 900);
        assert_same(&out, &page, 96..256, 0..900);
    }

    #[test]
    fn floating_button_appears_once() {
        let page = page(700);
        let out = stitch(&page, &[0, 90, 180, 270, 360, 450, 500], |image, top| {
            // Shows up only after some scrolling, as "back to top" does.
            if top > 100 {
                paint(image, 200..230, VIEW - 40..VIEW - 15, 9);
            }
        });
        assert_eq!(out.height(), 700);
        assert_same(&out, &page, 0..W, 0..650);
        assert_eq!(out.get_pixel(210, 670)[2], 9);
    }

    #[test]
    fn a_window_that_is_drawn_again_does_not_become_restless() {
        // Without a compositor, what was below the selector is blank at first.
        let page = page(400);
        let blank = RgbaImage::from_pixel(W, VIEW, Rgba([250, 250, 250, 255]));
        let shown = [&view(&page, 100), &blank, &view(&page, 100), &view(&page, 100)].map(|i| Frame::new(i.clone()));
        let [mut last, rest @ ..] = shown;
        let mut calm = Vec::new();
        for mut now in rest {
            calm.push(now.rests_after(&last));
            last = now;
        }
        assert_eq!(calm, [false, false, true]);
        assert_eq!(last.motion_after_scroll(&Frame::new(view(&page, 140)), None), Motion::Moved(40));
    }

    #[test]
    fn a_view_that_is_drawn_bit_by_bit_does_not_become_restless() {
        // Only the numbers of the rows change, and only one row at a time.
        let page = table(900);
        let (before, after) = (view(&page, 300), view(&page, 400));
        let mut last = Frame::new(before.clone());
        for drawn in (0..=VIEW).step_by(20) {
            let mut image = before.clone();
            imageops::replace(&mut image, &imageops::crop_imm(&after, 0, 0, W, drawn).to_image(), 0, 0);
            let mut now = Frame::new(image);
            now.rests_after(&last);
            last = now;
        }
        assert_eq!(Frame::new(before).motion_after_scroll(&last, None), Motion::Moved(100));
        assert_eq!(last.motion_after_scroll(&Frame::new(view(&page, 440)), None), Motion::Moved(40));
    }

    #[test]
    fn a_blinking_cursor_does_not_keep_the_view_from_resting() {
        let page = page(400);
        let mut with_cursor = view(&page, 100);
        paint(&mut with_cursor, 290..292, 20..32, 1);
        let (with, without) = (|| Frame::new(with_cursor.clone()), || Frame::new(view(&page, 100)));
        assert!(with().rests_after(&without()) && without().rests_after(&with()));
    }

    #[test]
    fn animation_alone_is_not_movement() {
        let page = page(400);
        let frame = |seed| {
            let mut image = view(&page, 100);
            paint(&mut image, 200..W, 0..90, seed);
            Frame::new(image)
        };
        assert_eq!(frame(1).motion_to(&frame(50)), Motion::Still);
    }

    #[test]
    fn moving_advert_at_the_end_of_a_page_is_not_movement() {
        // Hardly any text is left in view, the advert is most of what there is.
        let page = RgbaImage::from_pixel(W, 400, Rgba([250, 250, 250, 255]));
        let frame = |step: u32| {
            let mut image = view(&page, 100);
            paint(&mut image, 0..60, 150..158, 4);
            for (x, y) in (10..190).flat_map(|y| (200..W).map(move |x| (x, y))) {
                image.put_pixel(x, y, Rgba([(x * 3 + y + step) as u8, (y + step) as u8, 7, 255]));
            }
            Frame::new(image)
        };
        let (first, mut again, mut second, third) = (frame(0), frame(3), frame(6), frame(30));
        assert_eq!(second.motion_to(&third), Motion::Moved(24));
        again.note_changes(&first);
        second.note_changes(&again);
        assert_eq!(second.motion_to(&third), Motion::Still);

        let (mut heir, mut grandchild) = (frame(12), frame(18));
        heir.inherit(&second);
        assert_eq!(heir.motion_to(&third), Motion::Still);
        grandchild.inherit(&heir);
        assert_eq!(grandchild.motion_to(&third), Motion::Moved(12));
    }

    /// Rows of a table that only differ in their number.
    fn table(height: u32) -> RgbaImage {
        RgbaImage::from_fn(W, height, |x, y| {
            let (line, row) = if x < 32 { (y / 20 + 1, y % 20) } else { (0, y % 20) };
            let ink = row < 9 && hash(&[x as u8 / 3, line as u8, row as u8]) % 5 < 2;
            let v = if ink { 20 } else { 250 };
            Rgba([v, v, v, 255])
        })
    }

    #[test]
    fn rows_that_look_alike_are_told_apart() {
        let page = table(900);
        let shot = |top| Frame::new(view(&page, top));
        for shift in [40, 90, 120, 140] {
            let mut stitcher = Stitcher::new(shot(300));
            assert_eq!(stitcher.push(shot(300 + shift), Some(120)), Step::Added(shift));
            let mut stitcher = Stitcher::new(shot(300));
            assert_eq!(stitcher.push(shot(300 + shift), None), Step::Added(shift));
        }
    }

    #[test]
    fn unrelated_frames_are_rejected() {
        let page = page(900);
        let mut stitcher = Stitcher::new(Frame::new(view(&page, 0)));
        assert_eq!(stitcher.push(Frame::new(view(&page, 645)), None), Step::NoMatch);
        assert_eq!(stitcher.finish().height(), VIEW);
    }

    #[test]
    fn stops_before_the_image_becomes_too_tall() {
        let page = page(3000);
        let mut stitcher = Stitcher::new(Frame::new(view(&page, 0)));
        assert!(!stitcher.is_full());
        stitcher.pixels = vec![0; (MAX_HEIGHT - 300) * W as usize * 4];
        assert!(stitcher.is_full());
    }
}
