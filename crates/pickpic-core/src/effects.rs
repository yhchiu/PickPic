//! Annotations that change the picture below them. Colours are premultiplied.

use crate::annotate::Bounds;
use crate::{figures, Rect};
use image::RgbaImage;
use tiny_skia::{
    BlendMode, FillRule, FilterQuality, Mask, Paint, PathBuilder, Pattern, PixmapMut, PixmapRef, SpreadMode, Transform,
};

pub(crate) fn premultiply(image: &mut RgbaImage) {
    for p in image.pixels_mut().filter(|p| p[3] != 255) {
        let a = p[3] as u32;
        (0..3).for_each(|c| p[c] = ((p[c] as u32 * a + 127) / 255) as u8);
    }
}

pub(crate) fn unpremultiply(image: &mut RgbaImage) {
    for p in image.pixels_mut().filter(|p| p[3] != 255 && p[3] != 0) {
        let a = p[3] as u32;
        (0..3).for_each(|c| p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8);
    }
}

pub fn pixelate(canvas: &mut RgbaImage, area: Rect, block: u32) {
    let block = block.max(2);
    for by in (0..area.h).step_by(block as usize) {
        for bx in (0..area.w).step_by(block as usize) {
            let (w, h) = (block.min(area.w - bx), block.min(area.h - by));
            let (x0, y0) = (area.x as u32 + bx, area.y as u32 + by);
            let mut sum = [0u32; 4];
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let p = canvas.get_pixel(x, y);
                    (0..4).for_each(|c| sum[c] += p[c] as u32);
                }
            }
            let mean = image::Rgba(sum.map(|s| (s / (w * h)) as u8));
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    canvas.put_pixel(x, y, mean);
                }
            }
        }
    }
}

/// Three box blurs approximate a Gaussian. Only pixels inside the area are read,
/// so nothing bleeds in from outside.
pub fn blur(canvas: &mut RgbaImage, area: Rect, radius: u32) {
    let mut part = image::imageops::crop_imm(canvas, area.x as u32, area.y as u32, area.w, area.h).to_image();
    let (w, h, r) = (area.w as usize, area.h as usize, radius.max(1) as usize);
    let mut line = vec![[0u8; 4]; w.max(h)];
    let mut pass = |data: &mut [u8], start: usize, step: usize, len: usize| {
        for (i, slot) in line[..len].iter_mut().enumerate() {
            let at = start + i * step;
            slot.copy_from_slice(&data[at..at + 4]);
        }
        let mut sum = [0u32; 4];
        let mut count = 0u32;
        for p in &line[..r.min(len)] {
            (0..4).for_each(|c| sum[c] += p[c] as u32);
            count += 1;
        }
        for i in 0..len {
            if i + r < len {
                (0..4).for_each(|c| sum[c] += line[i + r][c] as u32);
                count += 1;
            }
            if i > r {
                (0..4).for_each(|c| sum[c] -= line[i - r - 1][c] as u32);
                count -= 1;
            }
            let at = start + i * step;
            (0..4).for_each(|c| data[at + c] = ((sum[c] + count / 2) / count) as u8);
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            pass(&mut part, y * w * 4, 4, w);
        }
        for x in 0..w {
            pass(&mut part, x * 4, w * 4, h);
        }
    }
    image::imageops::replace(canvas, &part, area.x as i64, area.y as i64);
}

/// Covers the area with what surrounds it. Taking the middle value of each side
/// ignores the odd letter that touches it, and blending between opposite sides
/// continues gradients.
pub fn erase(canvas: &mut RgbaImage, area: Rect) {
    let (w, h) = canvas.dimensions();
    let (x0, y0, x1, y1) = (area.x as u32, area.y as u32, area.right() as u32, area.bottom() as u32);
    let row = |y: u32| median((x0..x1).map(|x| canvas.get_pixel(x, y).0));
    let column = |x: u32| median((y0..y1).map(|y| canvas.get_pixel(x, y).0));
    let top = (y0 > 0).then(|| row(y0 - 1));
    let bottom = (y1 < h).then(|| row(y1));
    let left = (x0 > 0).then(|| column(x0 - 1));
    let right = (x1 < w).then(|| column(x1));
    // If there is something to hide right up to a gap, that is like the edge of the
    // picture.
    let solid = (y0..y1).all(|y| (x0..x1).all(|x| canvas.get_pixel(x, y)[3] == 255));
    let sides = [top, bottom, left, right];
    let some = sides.iter().flatten().any(|side| side[3] > 0.0);
    let [top, bottom, left, right] = sides.map(|side| side.filter(|side| !solid || !some || side[3] > 0.0));

    // At the edge of the picture the opposite side has to do.
    let pair = |a: Option<[f32; 4]>, b: Option<[f32; 4]>| Some((a.or(b)?, b.or(a)?));
    let middle = |(a, b): ([f32; 4], [f32; 4])| -> [f32; 4] { std::array::from_fn(|c| (a[c] + b[c]) / 2.0) };
    let (rows, columns) = match (pair(top, bottom), pair(left, right)) {
        (Some(rows), Some(columns)) => (rows, columns),
        (Some(rows), None) => (rows, (middle(rows), middle(rows))),
        (None, Some(columns)) => ((middle(columns), middle(columns)), columns),
        (None, None) => {
            let all = row(y0);
            ((all, all), (all, all))
        }
    };
    let (mid_rows, mid_columns) = (middle(rows), middle(columns));
    for y in y0..y1 {
        let v = (y - y0) as f32 / area.h as f32 + 0.5 / area.h as f32;
        for x in x0..x1 {
            let u = (x - x0) as f32 / area.w as f32 + 0.5 / area.w as f32;
            let color = std::array::from_fn(|c| {
                let down = rows.0[c] + (rows.1[c] - rows.0[c]) * v;
                let across = columns.0[c] + (columns.1[c] - columns.0[c]) * u;
                (down + across - (mid_rows[c] + mid_columns[c]) / 2.0).round().clamp(0.0, 255.0) as u8
            });
            canvas.put_pixel(x, y, image::Rgba(color));
        }
    }
}

fn median(pixels: impl Iterator<Item = [u8; 4]>) -> [f32; 4] {
    let mut counts = [[0u32; 256]; 4];
    let mut total = 0;
    for p in pixels {
        (0..4).for_each(|c| counts[c][p[c] as usize] += 1);
        total += 1;
    }
    counts.map(|counts| {
        let mut seen = 0;
        let middle = counts.iter().position(|n| {
            seen += n;
            seen * 2 > total
        });
        middle.unwrap_or(0) as f32
    })
}

/// Enlarges what is in the middle of the area, seen through an oval lens.
pub fn magnify(canvas: &mut RgbaImage, lens: Bounds, times: f32) {
    let (w, h) = canvas.dimensions();
    let (cx, cy) = ((lens.min.x + lens.max.x) / 2.0, (lens.min.y + lens.max.y) / 2.0);
    let (rx, ry) = ((lens.max.x - lens.min.x) / 2.0, (lens.max.y - lens.min.y) / 2.0);
    if rx < 0.5 || ry < 0.5 {
        return;
    }
    // A few pixels more for blending at the rim.
    let reach = |r: f32| r / times + 3.0;
    let (l, t) = ((cx - reach(rx)).floor() as i32, (cy - reach(ry)).floor() as i32);
    let (r, b) = ((cx + reach(rx)).ceil() as i32, (cy + reach(ry)).ceil() as i32);
    let source = Rect::new(l, t, (r - l).max(0) as u32, (b - t).max(0) as u32);
    let Some(source) = source.intersect(&Rect::new(0, 0, w, h)) else { return };
    let below = image::imageops::crop_imm(canvas, source.x as u32, source.y as u32, source.w, source.h).to_image();
    let Some(below) = PixmapRef::from_bytes(&below, source.w, source.h) else { return };
    let place = Transform::from_translate(source.x as f32 - cx, source.y as f32 - cy)
        .post_scale(times, times)
        .post_translate(cx, cy);
    let shader = Pattern::new(below, SpreadMode::Pad, FilterQuality::Bicubic, 1.0, place);
    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
    // Drawing with a transformation would move the enlarged picture as well.
    let oval = figures::oval(rx * 2.0, ry * 2.0)
        .and_then(|oval| oval.transform(Transform::from_translate(lens.min.x, lens.min.y)));
    let (Some(oval), Some(mut pixmap)) = (oval, PixmapMut::from_bytes(canvas, w, h)) else { return };
    pixmap.fill_path(&oval, &paint, FillRule::Winding, Transform::identity(), None);
}

/// Darkens everything outside the given areas. What is clear stays so.
pub fn darken_around(canvas: &mut RgbaImage, clear: impl Iterator<Item = Bounds>, percent: u32) {
    let (w, h) = canvas.dimensions();
    let (Some(mut mask), Some(everything)) =
        (Mask::new(w, h), tiny_skia::Rect::from_xywh(0.0, 0.0, w as f32, h as f32))
    else {
        return;
    };
    for b in clear {
        let area = tiny_skia::Rect::from_ltrb(b.min.x, b.min.y, b.max.x, b.max.y);
        if let Some(area) = area.filter(|a| a.width() > 0.0 && a.height() > 0.0) {
            mask.fill_path(&PathBuilder::from_rect(area), FillRule::Winding, true, Transform::identity());
        }
    }
    mask.invert();
    let mut paint = Paint::default();
    paint.set_color_rgba8(0, 0, 0, (percent.min(100) * 255 / 100) as u8);
    paint.blend_mode = BlendMode::SourceAtop;
    if let Some(mut pixmap) = PixmapMut::from_bytes(canvas, w, h) {
        pixmap.fill_rect(everything, &paint, Transform::identity(), Some(&mask));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::pt;
    use image::Rgba;

    fn grey(v: u32) -> Rgba<u8> {
        Rgba([v as u8, v as u8, v as u8, 255])
    }

    #[test]
    fn erasing_restores_a_plain_background_exactly() {
        let paper = Rgba([250, 244, 230, 255]);
        let mut image = RgbaImage::from_pixel(80, 60, paper);
        for (x, y) in [(20, 20), (21, 20), (40, 30), (50, 35)] {
            image.put_pixel(x, y, grey(0));
        }
        // A letter that reaches out of the area.
        (25..34).for_each(|y| image.put_pixel(60, y, grey(0)));
        erase(&mut image, Rect::new(15, 15, 46, 30));
        for (x, y) in [(15, 15), (20, 20), (40, 30), (50, 35), (60, 30), (60, 44)] {
            assert_eq!(image.get_pixel(x, y), &paper, "at {x}, {y}");
        }
    }

    #[test]
    fn erasing_continues_gradients() {
        let across = RgbaImage::from_fn(100, 50, |x, _| grey(x * 2));
        let slanted = RgbaImage::from_fn(100, 50, |x, y| grey(x + y * 2));
        for original in [across, slanted] {
            let mut image = original.clone();
            (30..60).for_each(|x| image.put_pixel(x, 25, grey(255)));
            erase(&mut image, Rect::new(20, 10, 60, 30));
            for (x, y) in [(20, 10), (45, 25), (79, 39), (25, 38)] {
                let off = image.get_pixel(x, y)[0].abs_diff(original.get_pixel(x, y)[0]);
                assert!(off <= 3, "off by {off} at {x}, {y}");
            }
        }
    }

    #[test]
    fn erasing_works_at_the_edges_of_the_picture() {
        for area in [Rect::new(0, 0, 10, 10), Rect::new(0, 20, 40, 5), Rect::new(0, 0, 40, 30)] {
            let mut image = RgbaImage::from_pixel(40, 30, grey(200));
            image.put_pixel(5, 5, grey(0));
            erase(&mut image, area);
            assert_eq!(image.get_pixel(area.x as u32 + 3, area.y as u32 + 3), &grey(200));
        }
    }

    #[test]
    fn a_lens_enlarges_its_middle() {
        // A dot of 6 pixels becomes one of 18.
        let dot = |x: u32, y: u32| (47..53).contains(&x) && (37..43).contains(&y);
        let mut image = RgbaImage::from_fn(100, 80, |x, y| grey(if dot(x, y) { 0 } else { 255 }));
        magnify(&mut image, Bounds { min: pt(20.0, 10.0), max: pt(80.0, 70.0) }, 3.0);
        let dark = (0..100).filter(|x| image.get_pixel(*x, 40)[0] < 128).count();
        assert!((17..=19).contains(&dark), "{dark} pixels wide");
        // Over the edge of the picture, and beside it.
        magnify(&mut image, Bounds { min: pt(-30.0, -30.0), max: pt(40.0, 40.0) }, 2.0);
        magnify(&mut image, Bounds { min: pt(300.0, 300.0), max: pt(340.0, 340.0) }, 2.0);
    }

    #[test]
    fn everything_but_the_chosen_areas_gets_darker() {
        let mut image = RgbaImage::from_pixel(100, 80, grey(200));
        let area = |l, t, r, b| Bounds { min: pt(l, t), max: pt(r, b) };
        darken_around(&mut image, [area(10.0, 10.0, 40.0, 40.0), area(30.0, 30.0, 60.0, 60.0)].into_iter(), 50);
        for (x, y) in [(10, 10), (35, 35), (59, 59)] {
            assert_eq!(image.get_pixel(x, y), &grey(200), "at {x}, {y}");
        }
        for (x, y) in [(9, 20), (50, 20), (80, 70)] {
            assert!((98..=102).contains(&image.get_pixel(x, y)[0]), "at {x}, {y}");
        }
    }
}
