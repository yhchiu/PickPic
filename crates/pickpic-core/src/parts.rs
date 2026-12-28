//! Finds the parts of windows in a picture of the screen, such as buttons, input
//! fields, panels and photos, so that they can be selected with a click.
//!
//! Pixels that differ little from their neighbours form areas. The outline of an area
//! is one candidate, and so is that of every hole in it, which is how things are found
//! that have no background of their own. What is nearly a rectangle is kept.

use crate::{Rect, RgbaImage};

/// Neighbours in the same area differ by no more than this in every channel. More would
/// let areas run into each other at blurred corners, less would break up gradients.
const SMOOTH: u8 = 2;
/// Smaller than this are letters and icons, at a scale of 100 %.
const LEAST: (f32, f32) = (24.0, 16.0);
/// How much of a rectangle its rows and its columns have to fill, for corners that are
/// round.
const FULL: f64 = 0.95;
/// The same for what is too large or too wide for a letter, and for circles among those.
const LARGE: f64 = 0.85;
const CIRCLE: f64 = 0.74;
/// Candidates whose sides are this close to each other are the same thing with and
/// without its border or shadow, at a scale of 100 %.
const CLOSE: f32 = 4.0;
/// The border belongs to it if it stands out this much, compared to the clearest edge.
const BORDER: f64 = 0.4;

/// Pixels `start..end` of a row.
#[derive(Clone, Copy, Debug)]
struct Run {
    row: u32,
    start: u32,
    end: u32,
}

impl Run {
    fn overlap(&self, other: &Run) -> std::ops::Range<u32> {
        self.start.max(other.start)..self.end.min(other.end)
    }
}

/// Sets that can be joined.
struct Sets(Vec<u32>);

impl Sets {
    fn add(&mut self) -> u32 {
        self.0.push(self.0.len() as u32);
        self.0.len() as u32 - 1
    }

    fn find(&mut self, mut of: u32) -> u32 {
        while self.0[of as usize] != of {
            let next = self.0[self.0[of as usize] as usize];
            self.0[of as usize] = next;
            of = next;
        }
        of
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// The parts within `area` of the picture, in no particular order. Nothing is looked for
/// in the places that are `hidden` by other windows. At a `scale` of 2 everything on the
/// screen is twice as large.
pub fn find(image: &RgbaImage, area: Rect, hidden: &[Rect], scale: f32) -> Vec<Rect> {
    let Some(area) = area.intersect(&Rect::new(0, 0, image.width(), image.height())) else { return Vec::new() };
    let least = ((LEAST.0 * scale) as u32, (LEAST.1 * scale) as u32);
    let mut found = Vec::new();
    for runs in areas(image, area, hidden, least) {
        found.extend(outline(&runs, least));
        found.extend(holes(&runs).iter().filter_map(|hole| outline(hole, least)));
    }
    let candidates = found.into_iter().map(|part| (part, contrast(image, area, part))).collect();
    distinct(candidates, area, (CLOSE * scale) as i32)
}

/// The areas that are large enough, each as its runs from top to bottom.
fn areas(image: &RgbaImage, area: Rect, hidden: &[Rect], least: (u32, u32)) -> Vec<Vec<Run>> {
    let pixels = image.as_raw().as_chunks::<4>().0;
    let width = image.width() as usize;
    let alike = |a: usize, b: usize| {
        let (a, b) = (pixels[a], pixels[b]);
        (0..3).all(|c| a[c].abs_diff(b[c]) <= SMOOTH)
    };
    let (left, right) = (area.x as u32, area.right() as u32);
    let mut runs: Vec<Run> = Vec::new();
    let mut sets = Sets(Vec::new());
    let mut above = 0..0;
    for row in area.y as u32..area.bottom() as u32 {
        let begin = runs.len();
        let line = row as usize * width;
        for (from, to) in visible(row as i32, (left, right), hidden) {
            let mut start = from;
            for x in from + 1..=to {
                if x == to || !alike(line + x as usize - 1, line + x as usize) {
                    runs.push(Run { row, start, end: x });
                    sets.add();
                    start = x;
                }
            }
        }
        let mut upper = above.start;
        for lower in begin..runs.len() {
            while upper < above.end && runs[upper].end <= runs[lower].start {
                upper += 1;
            }
            let mut other = upper;
            while other < above.end && runs[other].start < runs[lower].end {
                let (a, b) = (sets.find(other as u32), sets.find(lower as u32));
                let touching = |x: u32| alike(line + x as usize - width, line + x as usize);
                if a != b && runs[other].overlap(&runs[lower]).any(touching) {
                    sets.join(a, b);
                }
                other += 1;
            }
        }
        above = begin..runs.len();
    }

    // Noise makes millions of tiny areas, so there is one number for each: first its last
    // row, then the place of those that are high enough.
    let mut places = vec![0; runs.len()];
    for (i, run) in runs.iter().enumerate() {
        places[sets.find(i as u32) as usize] = run.row;
    }
    let mut areas: Vec<Vec<Run>> = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        let set = sets.find(i as u32) as usize;
        if set == i {
            let high = places[i] - run.row + 1 >= least.1;
            places[i] = if high { areas.len() as u32 } else { u32::MAX };
            areas.extend(high.then(Vec::new));
        }
        if let Some(area) = areas.get_mut(places[set] as usize) {
            area.push(*run);
        }
    }
    let wide = |area: &Vec<Run>| {
        let start = area.iter().map(|run| run.start).min();
        area.iter().map(|run| run.end).max() >= start.map(|start| start + least.0)
    };
    areas.retain(wide);
    areas
}

/// What is left of a row between the windows in front.
fn visible(row: i32, (left, right): (u32, u32), hidden: &[Rect]) -> Vec<(u32, u32)> {
    let mut left_over = vec![(left, right)];
    for window in hidden.iter().filter(|window| (window.y..window.bottom()).contains(&row)) {
        let (from, to) = (window.x.max(0) as u32, window.right().max(0) as u32);
        let around = |(a, b): (u32, u32)| [(a, b.min(from)), (a.max(to), b)].into_iter().filter(|(a, b)| a < b);
        left_over = left_over.into_iter().flat_map(around).collect();
    }
    left_over
}

/// What an area surrounds completely.
fn holes(runs: &[Run]) -> Vec<Vec<Run>> {
    let mut gaps: Vec<Run> = Vec::new();
    let mut sets = Sets(Vec::new());
    // The first one stands for everything around the area.
    let outside = sets.add();
    let rows: Vec<&[Run]> = runs.chunk_by(|a, b| a.row == b.row).collect();
    let mut above = 0..0;
    for (n, row) in rows.iter().enumerate() {
        let begin = gaps.len();
        let edge = n == 0 || n + 1 == rows.len();
        for pair in row.windows(2) {
            let gap = Run { row: pair[0].row, start: pair[0].end, end: pair[1].start };
            let set = sets.add();
            // Beside the row before, or there is none.
            let beside = |other: &[Run]| gap.start < other[0].start || gap.end > other[other.len() - 1].end;
            if edge || beside(rows[n - 1]) || beside(rows[n + 1]) {
                sets.join(set, outside);
            }
            gaps.push(gap);
        }
        let mut upper = above.start;
        for lower in begin..gaps.len() {
            while upper < above.end && gaps[upper].end <= gaps[lower].start {
                upper += 1;
            }
            let mut other = upper;
            while other < above.end && gaps[other].start < gaps[lower].end {
                sets.join(other as u32 + 1, lower as u32 + 1);
                other += 1;
            }
        }
        above = begin..gaps.len();
    }
    let mut places = vec![usize::MAX; gaps.len() + 1];
    let mut holes: Vec<Vec<Run>> = Vec::new();
    for (i, gap) in gaps.iter().enumerate() {
        let set = sets.find(i as u32 + 1);
        if set == outside {
            continue;
        }
        let place = &mut places[set as usize];
        if *place == usize::MAX {
            *place = holes.len();
            holes.push(Vec::new());
        }
        holes[*place].push(*gap);
    }
    holes
}

/// The rectangle around the runs, if they nearly are one. What is missing inside does
/// not matter.
fn outline(runs: &[Run], least: (u32, u32)) -> Option<Rect> {
    let (first, last) = (runs.first()?.row, runs.last()?.row);
    let start = runs.iter().map(|run| run.start).min()?;
    let end = runs.iter().map(|run| run.end).max()?;
    let (w, h) = (end - start, last - first + 1);
    if w < least.0 || h < least.1 {
        return None;
    }
    let whole = w as f64 * h as f64;
    let rows = runs.chunk_by(|a, b| a.row == b.row).map(|row| (row[row.len() - 1].end - row[0].start) as u64);
    let across = rows.sum::<u64>() as f64 / whole;
    let required = match (w.min(h) >= least.1 * 2, w.max(h) as f64 / w.min(h) as f64) {
        (true, ratio) if ratio < 1.1 => CIRCLE,
        (large, ratio) if large || ratio >= 1.8 => LARGE,
        _ => FULL,
    };
    let enough = |share: f64| share >= required;
    if !enough(across) {
        return None;
    }
    // The first and the last row in each column.
    let mut columns = vec![(u32::MAX, 0); w as usize];
    for run in runs {
        for column in &mut columns[(run.start - start) as usize..(run.end - start) as usize] {
            *column = (column.0.min(run.row), run.row);
        }
    }
    let down: u64 = columns.iter().filter(|c| c.0 != u32::MAX).map(|c| (c.1 - c.0 + 1) as u64).sum();
    enough(down as f64 / whole).then(|| Rect::new(start as i32, first as i32, w, h))
}

/// How clearly the picture changes at the sides of a part, on average. Sides at the end of
/// the area do not count.
fn contrast(image: &RgbaImage, area: Rect, part: Rect) -> f64 {
    const SAMPLES: i32 = 24;
    let differ = |a: (i32, i32), b: (i32, i32)| {
        let (a, b) = (image.get_pixel(a.0 as u32, a.1 as u32), image.get_pixel(b.0 as u32, b.1 as u32));
        (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0) as f64
    };
    // Corners may be round, so only the middle half counts.
    let along = |from: i32, length: u32| {
        let length = length as i32;
        (0..SAMPLES).map(move |i| from + length / 4 + length / 2 * i / SAMPLES)
    };
    let mut sides = Vec::new();
    for (inside, outside) in [(part.x, part.x - 1), (part.right() - 1, part.right())] {
        if (area.x..area.right()).contains(&outside) {
            sides.push(along(part.y, part.h).map(|y| differ((inside, y), (outside, y))).sum::<f64>());
        }
    }
    for (inside, outside) in [(part.y, part.y - 1), (part.bottom() - 1, part.bottom())] {
        if (area.y..area.bottom()).contains(&outside) {
            sides.push(along(part.x, part.w).map(|x| differ((x, inside), (x, outside))).sum::<f64>());
        }
    }
    sides.iter().sum::<f64>() / (sides.len().max(1) as f64 * SAMPLES as f64)
}

/// One of each group of candidates that are almost the same, and not the area itself.
fn distinct(mut candidates: Vec<(Rect, f64)>, area: Rect, close: i32) -> Vec<Rect> {
    let similar = |a: &Rect, b: &Rect| {
        let sides = [a.x - b.x, a.y - b.y, a.right() - b.right(), a.bottom() - b.bottom()];
        sides.iter().all(|distance| distance.abs() <= close)
    };
    candidates.retain(|(part, _)| !similar(part, &area));
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept = Vec::new();
    while let Some((clearest, contrast)) = candidates.first().copied() {
        let size = |part: &Rect| part.w as u64 * part.h as u64;
        let same = candidates.iter().filter(|(part, _)| similar(part, &clearest));
        let whole = same.filter(|(_, other)| *other >= contrast * BORDER).map(|(part, _)| *part).max_by_key(size);
        kept.push(whole.unwrap_or(clearest));
        candidates.retain(|(part, _)| !similar(part, &clearest));
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::rgb;

    const PAGE: Rect = Rect::new(0, 0, 400, 300);

    /// A page in light grey with these filled rectangles on it.
    fn page(boxes: &[(Rect, [u8; 3])]) -> RgbaImage {
        RgbaImage::from_fn(PAGE.w, PAGE.h, |x, y| {
            let on = boxes.iter().rev().find(|(part, _)| part.contains(x as i32, y as i32));
            on.map_or(rgb(245, 245, 245), |(_, [r, g, b])| rgb(*r, *g, *b))
        })
    }

    fn sorted(mut parts: Vec<Rect>) -> Vec<Rect> {
        parts.sort_by_key(|part| std::cmp::Reverse(part.w * part.h));
        parts
    }

    #[test]
    fn panels_and_what_is_in_them_are_found() {
        let (card, button) = (Rect::new(40, 30, 200, 150), Rect::new(60, 120, 80, 28));
        // A little darker, and letters are too small to count.
        let letter = Rect::new(70, 126, 8, 14);
        let page = page(&[(card, [255; 3]), (button, [30, 90, 220]), (letter, [255; 3])]);
        assert_eq!(sorted(find(&page, PAGE, &[], 1.0)), [card, button]);
        // The same elsewhere on the screen, and only there.
        let half = Rect::new(20, 10, 230, 180);
        assert_eq!(sorted(find(&page, half, &[], 1.0)), [card, button]);
        // On a screen with twice the scale the button would be tiny.
        assert_eq!(find(&page, PAGE, &[], 2.0), [card]);
    }

    #[test]
    fn a_border_belongs_to_it_but_a_shadow_does_not() {
        let card = Rect::new(100, 80, 120, 90);
        let around = |n: i32| Rect::new(card.x - n, card.y - n, card.w + 2 * n as u32, card.h + 2 * n as u32);
        let border = page(&[(around(1), [190; 3]), (card, [255; 3])]);
        assert_eq!(find(&border, PAGE, &[], 1.0), [around(1)]);
        // Darker towards the card, in steps that make areas of their own.
        let shadow = page(&[(around(3), [241; 3]), (around(2), [237; 3]), (around(1), [233; 3]), (card, [255; 3])]);
        assert_eq!(find(&shadow, PAGE, &[], 1.0), [card]);
    }

    #[test]
    fn things_without_a_background_are_holes_in_another() {
        let photo = Rect::new(50, 60, 90, 70);
        let mut page = page(&[]);
        for (x, y, p) in page.enumerate_pixels_mut() {
            if photo.contains(x as i32, y as i32) {
                let noise = (x * 7919 + y * 104_729) % 200;
                *p = rgb(noise as u8, (noise * 3 % 200) as u8, 40);
            }
        }
        assert_eq!(find(&page, PAGE, &[], 1.0), [photo]);
    }

    #[test]
    fn round_things_count_unless_they_may_be_letters() {
        let disc = |r: i32| {
            RgbaImage::from_fn(PAGE.w, PAGE.h, |x, y| {
                let (x, y) = (x as i32 - 100, y as i32 - 100);
                if x * x + y * y <= r * r {
                    rgb(200, 90, 20)
                } else {
                    rgb(245, 245, 245)
                }
            })
        };
        assert_eq!(find(&disc(22), PAGE, &[], 1.0), [Rect::new(78, 78, 45, 45)]);
        assert_eq!(find(&disc(13), PAGE, &[], 1.0), []);
        // An L and an H.
        let ink = [20; 3];
        for letter in [
            [Rect::new(50, 50, 10, 60), Rect::new(50, 100, 50, 10), Rect::default()],
            [Rect::new(50, 50, 10, 60), Rect::new(90, 50, 10, 60), Rect::new(50, 75, 50, 10)],
        ] {
            assert_eq!(find(&page(&letter.map(|part| (part, ink))), PAGE, &[], 1.0), []);
        }
    }

    #[test]
    fn windows_in_front_are_left_out() {
        let (card, other) = (Rect::new(40, 30, 120, 100), Rect::new(260, 40, 60, 40));
        let front = Rect::new(200, 0, 200, 300);
        let page = page(&[(card, [255; 3]), (front, [90; 3]), (other, [255; 3])]);
        assert_eq!(find(&page, Rect::new(0, 0, 400, 300), &[front], 1.0), [Rect::new(0, 0, 200, 300), card]);
        assert_eq!(find(&page, front, &[], 1.0), [other]);
        assert_eq!(find(&page, PAGE, &[Rect::new(-10, -10, 500, 500)], 1.0), []);
        assert_eq!(find(&page, Rect::new(500, 0, 10, 10), &[], 1.0), []);
    }

    #[test]
    fn gradients_do_not_break_up() {
        let bar = Rect::new(50, 40, 200, 40);
        let mut page = page(&[]);
        for (x, y, p) in page.enumerate_pixels_mut() {
            if bar.contains(x as i32, y as i32) {
                *p = rgb(60 + 2 * (y as u8 - 40), 90, 160);
            }
        }
        assert_eq!(find(&page, PAGE, &[], 1.0), [bar]);
    }
}
