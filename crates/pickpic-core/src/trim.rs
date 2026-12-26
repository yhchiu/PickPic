//! Effects that change the outline of a picture, and a border that follows it.
//! What they cut off becomes transparent. Colours are premultiplied.

use crate::output;
use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use tiny_skia::{
    FillRule, FilterQuality, Paint, PathBuilder, Pattern, PixmapMut, PixmapPaint, PixmapRef, Rect, SpreadMode,
    Transform,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Round {
    pub radius: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rotate {
    /// Clockwise.
    pub degrees: i32,
}

/// Edges as if the picture was torn off a sheet of paper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Torn {
    /// How far the tears reach into the picture.
    pub depth: u32,
    /// How long they are along the edge.
    pub length: u32,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
    pub left: bool,
}

impl Default for Round {
    fn default() -> Self {
        Self { radius: 12 }
    }
}

impl Default for Rotate {
    fn default() -> Self {
        Self { degrees: 90 }
    }
}

impl Default for Torn {
    fn default() -> Self {
        Self { depth: 14, length: 40, top: false, right: false, bottom: true, left: false }
    }
}

/// Leaves only a part of a pixel.
fn fade(p: &mut Rgba<u8>, share: f32) {
    if share < 1.0 {
        p.0 = p.0.map(|v| (v as f32 * share + 0.5) as u8);
    }
}

impl Round {
    pub(crate) fn apply(&self, mut image: RgbaImage) -> RgbaImage {
        let (w, h) = image.dimensions();
        let r = self.radius.min(w / 2).min(h / 2);
        for y in 0..r {
            for x in 0..r {
                let away = |v: u32| r as f32 - v as f32 - 0.5;
                let share = (r as f32 + 0.5 - away(x).hypot(away(y))).clamp(0.0, 1.0);
                for (x, y) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                    fade(image.get_pixel_mut(x, y), share);
                }
            }
        }
        image
    }
}

impl Rotate {
    /// Size of the result, and how the picture gets there.
    pub(crate) fn placement(&self, w: u32, h: u32) -> ((u32, u32), Transform) {
        let (w, h) = (w as f32, h as f32);
        let turned = match self.degrees.rem_euclid(360) {
            // Without errors from rounding.
            0 => return ((w as u32, h as u32), Transform::identity()),
            90 => return ((h as u32, w as u32), Transform::from_row(0.0, 1.0, -1.0, 0.0, h, 0.0)),
            180 => return ((w as u32, h as u32), Transform::from_row(-1.0, 0.0, 0.0, -1.0, w, h)),
            270 => return ((h as u32, w as u32), Transform::from_row(0.0, -1.0, 1.0, 0.0, 0.0, w)),
            degrees => Transform::from_translate(-w / 2.0, -h / 2.0).post_rotate(degrees as f32),
        };
        let (sin, cos) = (turned.kx.abs(), turned.sx.abs());
        let size = ((w * cos + h * sin).ceil(), (w * sin + h * cos).ceil());
        ((size.0 as u32, size.1 as u32), turned.post_translate(size.0 / 2.0, size.1 / 2.0))
    }

    pub(crate) fn apply(&self, image: RgbaImage) -> RgbaImage {
        match self.degrees.rem_euclid(360) {
            0 => return image,
            90 => return imageops::rotate90(&image),
            180 => return imageops::rotate180(&image),
            270 => return imageops::rotate270(&image),
            _ => {}
        }
        let (w, h) = image.dimensions();
        let (size, place) = self.placement(w, h);
        let mut out = RgbaImage::new(size.0, size.1);
        let source = PixmapRef::from_bytes(&image, w, h);
        let sheet = Rect::from_xywh(0.0, 0.0, w as f32, h as f32).map(PathBuilder::from_rect);
        let sheet = sheet.and_then(|sheet| sheet.transform(place));
        let target = PixmapMut::from_bytes(&mut out, size.0, size.1);
        if let (Some(source), Some(sheet), Some(mut target)) = (source, sheet, target) {
            let shader = Pattern::new(source, SpreadMode::Pad, FilterQuality::Bicubic, 1.0, place);
            let paint = Paint { shader, anti_alias: true, ..Paint::default() };
            target.fill_path(&sheet, &paint, FillRule::Winding, Transform::identity(), None);
        }
        out
    }
}

/// Places along one pixel at which a torn edge is worked out, which smooths it.
const SAMPLES: usize = 4;

/// Numbers from 0 to 1 that look random, and are the same every time.
fn noise(seed: u32, index: u32) -> f32 {
    let mut v = seed.wrapping_mul(0x9E37_79B9) ^ index.wrapping_mul(0x85EB_CA6B);
    for (shift, factor) in [(15, 0x2C1B_3C6D), (12, 0x297A_2D39)] {
        v = (v ^ (v >> shift)).wrapping_mul(factor);
    }
    (v ^ (v >> 15)) as f32 / u32::MAX as f32
}

impl Torn {
    /// How much is missing along an edge of this many pixels.
    fn tear(&self, seed: u32, pixels: u32) -> Vec<f32> {
        let depth = self.depth.min(1000) as f32;
        let along = |seed: u32, at: f32, length: f32| {
            let (index, part) = ((at / length).floor(), (at / length).fract());
            let (from, to) = (noise(seed, index as u32), noise(seed, index as u32 + 1));
            from + (to - from) * part
        };
        let length = self.length.clamp(4, 1000) as f32;
        let at = |i: usize| (i as f32 + 0.5) / SAMPLES as f32;
        // Long tears, whose edges are frayed.
        let share = |at: f32| {
            0.62 * along(seed, at, length)
                + 0.26 * along(seed + 10, at, (length / 5.0).max(2.0))
                + 0.12 * along(seed + 20, at, 2.0)
        };
        (0..pixels as usize * SAMPLES).map(|i| depth * share(at(i))).collect()
    }

    pub(crate) fn apply(&self, mut image: RgbaImage) -> RgbaImage {
        let (w, h) = image.dimensions();
        for (seed, on) in [(1, self.top), (2, self.right), (3, self.bottom), (4, self.left)] {
            if !on {
                continue;
            }
            let (along, across) = if seed % 2 == 1 { (w, h) } else { (h, w) };
            for (i, missing) in self.tear(seed, along).as_chunks::<SAMPLES>().0.iter().enumerate() {
                let most = missing.iter().fold(0.0_f32, |most, v| most.max(*v)).ceil() as u32;
                for inward in 0..most.min(across) {
                    let kept = |missing: &f32| (inward as f32 + 1.0 - missing).clamp(0.0, 1.0);
                    let share = missing.iter().map(kept).sum::<f32>() / SAMPLES as f32;
                    let (x, y) = match seed {
                        1 => (i as u32, inward),
                        2 => (w - 1 - inward, i as u32),
                        3 => (i as u32, h - 1 - inward),
                        _ => (inward, i as u32),
                    };
                    fade(image.get_pixel_mut(x, y), share);
                }
            }
        }
        image
    }
}

/// The picture with a border around everything that is not transparent.
pub(crate) fn outlined(image: &RgbaImage, width: u32, color: [u8; 3]) -> RgbaImage {
    let (w, h) = (image.width() + 2 * width, image.height() + 2 * width);
    let [r, g, b] = color;
    if image.pixels().all(|p| p[3] == 255) {
        let mut out = RgbaImage::from_pixel(w, h, output::rgb(r, g, b));
        imageops::replace(&mut out, image, width as i64, width as i64);
        return out;
    }
    let mut out = RgbaImage::new(w, h);
    let columns = heights(image, width);
    let mut hull = Hull::default();
    for (row, near) in out.chunks_exact_mut(w as usize * 4).zip(columns.chunks_exact(w as usize)) {
        hull.measure(near, |x, distance| {
            // The nearest pixels beside the picture are one pixel away.
            let share = (width as f32 + 1.0 - distance).clamp(0.0, 1.0);
            let part = |v: u8| (v as f32 * share + 0.5) as u8;
            row[x * 4..x * 4 + 4].copy_from_slice(&[part(r), part(g), part(b), part(255)]);
        });
    }
    let source = PixmapRef::from_bytes(image, image.width(), image.height());
    if let (Some(source), Some(mut target)) = (source, PixmapMut::from_bytes(&mut out, w, h)) {
        let at = width as i32;
        target.draw_pixmap(at, at, source, &PixmapPaint::default(), Transform::identity(), None);
    }
    out
}

const FAR: u16 = u16::MAX;

/// For every pixel of the larger picture, how far up or down the next one is that
/// belongs to the picture, or [`FAR`].
fn heights(image: &RgbaImage, width: u32) -> Vec<u16> {
    let (w, h) = ((image.width() + 2 * width) as usize, (image.height() + 2 * width) as usize);
    let mut near = vec![FAR; w * h];
    for (x, y, _) in image.enumerate_pixels().filter(|(.., p)| p[3] >= 128) {
        near[(y + width) as usize * w + (x + width) as usize] = 0;
    }
    let limit = width as u16 + 1;
    let next = |v: u16| if v < limit { v + 1 } else { FAR };
    for i in w..near.len() {
        near[i] = near[i].min(next(near[i - w]));
    }
    for i in (0..near.len() - w).rev() {
        near[i] = near[i].min(next(near[i + w]));
    }
    near
}

/// Finds the distances in a row from those in the columns, as the lowest of many
/// parabolas (Felzenszwalb and Huttenlocher).
#[derive(Default)]
struct Hull {
    /// Middle of a parabola, its height, and from where on it is the lowest.
    parts: Vec<(f32, f32, f32)>,
}

impl Hull {
    fn measure(&mut self, near: &[u16], mut found: impl FnMut(usize, f32)) {
        self.parts.clear();
        for (x, height) in near.iter().enumerate().filter(|(_, height)| **height != FAR) {
            let (x, height) = (x as f32, (*height as f32).powi(2));
            let mut from = f32::NEG_INFINITY;
            while let Some((middle, low, start)) = self.parts.last().copied() {
                from = ((height + x * x) - (low + middle * middle)) / (2.0 * (x - middle));
                if from > start {
                    break;
                }
                self.parts.pop();
                from = f32::NEG_INFINITY;
            }
            self.parts.push((x, height, from));
        }
        if self.parts.is_empty() {
            return;
        }
        let mut part = 0;
        for x in 0..near.len() {
            while self.parts.get(part + 1).is_some_and(|next| next.2 <= x as f32) {
                part += 1;
            }
            let (middle, height, _) = self.parts[part];
            found(x, ((x as f32 - middle).powi(2) + height).sqrt());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAPER: Rgba<u8> = output::rgb(240, 230, 220);

    fn paper(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, PAPER)
    }

    #[test]
    fn corners_become_round() {
        let out = Round { radius: 20 }.apply(paper(100, 60));
        for (x, y) in [(0, 0), (99, 0), (0, 59), (99, 59), (4, 4)] {
            assert_eq!(out.get_pixel(x, y)[3], 0, "at {x}, {y}");
        }
        for (x, y) in [(20, 0), (0, 20), (50, 30), (7, 7), (92, 52)] {
            assert_eq!(out.get_pixel(x, y), &PAPER, "at {x}, {y}");
        }
        // The missing area is that of a square less a quarter of a circle.
        let missing: f64 = out.pixels().map(|p| 1.0 - p[3] as f64 / 255.0).sum();
        let expected = 400.0 * (4.0 - std::f64::consts::PI);
        assert!((missing - expected).abs() < 4.0, "{missing} rather than {expected}");
        // Not more than there is.
        assert_eq!(Round { radius: 500 }.apply(paper(10, 40)).get_pixel(5, 20), &PAPER);
        assert_eq!(Round { radius: 0 }.apply(paper(10, 40)), paper(10, 40));
        assert_eq!(Round { radius: 9 }.apply(paper(1, 1)), paper(1, 1));
    }

    /// Where the only dark pixels are.
    fn dark(image: &RgbaImage) -> (f32, f32) {
        let mut sums = (0.0, 0.0, 0.0);
        for (x, y, p) in image.enumerate_pixels().filter(|(.., p)| p[3] == 255) {
            let weight = 255.0 - p[1] as f32;
            sums = (sums.0 + (x as f32 + 0.5) * weight, sums.1 + (y as f32 + 0.5) * weight, sums.2 + weight);
        }
        (sums.0 / sums.2, sums.1 / sums.2)
    }

    #[test]
    fn turning_moves_everything_to_where_it_says() {
        let mut image = RgbaImage::from_pixel(90, 40, output::rgb(255, 255, 255));
        for (x, y) in [(70, 10), (71, 10), (70, 11), (71, 11)] {
            image.put_pixel(x, y, output::rgb(0, 0, 0));
        }
        for degrees in [0, 90, 180, 270, -90, 360, 30, -7, 135, 1] {
            let rotate = Rotate { degrees };
            let out = rotate.apply(image.clone());
            let (size, place) = rotate.placement(90, 40);
            assert_eq!(out.dimensions(), size, "{degrees}");
            let mut spot = tiny_skia::Point::from_xy(71.0, 11.0);
            place.map_point(&mut spot);
            let (x, y) = dark(&out);
            assert!((x - spot.x).abs() < 0.3 && (y - spot.y).abs() < 0.3, "{degrees}: {x}, {y} for {spot:?}");
        }
        assert_eq!(Rotate { degrees: 90 }.apply(image.clone()).get_pixel(40 - 11, 70), &output::rgb(0, 0, 0));
        let slanted = Rotate { degrees: 45 }.apply(image);
        assert_eq!((slanted.dimensions(), slanted.get_pixel(0, 0)[3]), ((92, 92), 0));
    }

    #[test]
    fn tears_stay_within_their_depth_and_their_sides() {
        let torn = Torn { depth: 12, length: 30, top: false, right: true, bottom: true, left: false };
        let out = torn.apply(paper(200, 150));
        assert_eq!(out.dimensions(), (200, 150));
        let whole = |x: u32, y: u32| out.get_pixel(x, y) == &PAPER;
        assert!((0..188).all(|x| (0..138).all(|y| whole(x, y))), "the inside is as before");
        let missing = |line: Vec<(u32, u32)>| line.iter().filter(|(x, y)| out.get_pixel(*x, *y)[3] == 0).count();
        assert!(missing((0..180).map(|x| (x, 149)).collect()) > 150);
        assert!(missing((0..130).map(|y| (199, y)).collect()) > 100);
        // Neither straight nor all the way.
        let depths: Vec<usize> = (0..180).map(|x| missing((138..150).map(|y| (x, y)).collect())).collect();
        let (least, most) = (depths.iter().min().unwrap(), depths.iter().max().unwrap());
        assert!(most - least >= 5 && *most <= 12, "{least} to {most}");
        // What the preview shows is what is saved.
        assert_eq!(torn.apply(paper(200, 150)), out);
        // Deeper than the picture.
        Torn { depth: 100, top: true, left: true, ..torn }.apply(paper(20, 5));
    }

    #[test]
    fn a_border_follows_the_outline() {
        let round = Round { radius: 30 }.apply(paper(100, 80));
        let out = outlined(&round, 6, [255, 0, 0]);
        assert_eq!(out.dimensions(), (112, 92));
        let red = output::rgb(255, 0, 0);
        for (x, y) in [(50, 0), (50, 5), (0, 40), (111, 40), (50, 91)] {
            assert_eq!(out.get_pixel(x, y), &red, "at {x}, {y}");
        }
        assert_eq!((out.get_pixel(50, 6), out.get_pixel(0, 0)[3]), (&PAPER, 0));
        // It is as wide at the corner as elsewhere: the circles around (36, 36) have
        // radii of 30 and 36.
        let along = |r: f32| (36.0 - r * std::f32::consts::FRAC_1_SQRT_2) as u32;
        let (outer, inner) = (along(34.5), along(31.5));
        assert_eq!((out.get_pixel(outer, outer), out.get_pixel(inner, inner)), (&red, &red));
        assert_eq!(out.get_pixel(along(38.0), along(38.0))[3], 0);
        assert_eq!(out.get_pixel(along(28.0), along(28.0)), &PAPER);
        // No light gap between the two.
        let row: Vec<_> = (0..46).map(|x| out.get_pixel(x, 14)[3]).collect();
        let start = row.iter().position(|a| *a > 0).unwrap();
        assert!(row[start + 1..].iter().all(|a| *a == 255), "{row:?}");
        // Without anything transparent, it is as straight as ever.
        assert_eq!(outlined(&paper(20, 10), 3, [255, 0, 0]).get_pixel(0, 0), &red);
        assert!(outlined(&RgbaImage::new(5, 5), 2, [255, 0, 0]).pixels().all(|p| p[3] == 0));
    }

    #[test]
    fn distances_are_exact() {
        let mut image = RgbaImage::new(40, 30);
        let spots = [(3u32, 4u32), (30, 20), (31, 6)];
        spots.iter().for_each(|(x, y)| image.put_pixel(*x, *y, PAPER));
        let near = heights(&image, 50);
        let mut hull = Hull::default();
        for (y, row) in near.as_chunks::<140>().0.iter().enumerate() {
            hull.measure(row, |x, distance| {
                let away = |(sx, sy): &(u32, u32)| (x as f32 - 50.0 - *sx as f32).hypot(y as f32 - 50.0 - *sy as f32);
                let expected = spots.iter().map(away).fold(f32::MAX, f32::min);
                // Further than needed, they may be missing.
                assert!((distance - expected).abs() < 0.01 || distance > 51.0, "{distance} for {expected}");
            });
        }
    }
}
