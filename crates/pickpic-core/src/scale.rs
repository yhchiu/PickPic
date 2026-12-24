//! Resizing pictures in good quality.

use image::RgbaImage;

/// How much each of the old pixels contributes to one new pixel.
struct Share {
    first: usize,
    weights: Vec<f32>,
}

/// Catmull-Rom, a compromise between sharp and smooth.
fn kernel(x: f32) -> f32 {
    match x.abs() {
        x if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
        x if x < 2.0 => ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0,
        _ => 0.0,
    }
}

fn shares(from: u32, to: u32) -> Vec<Share> {
    let ratio = from as f32 / to as f32;
    // When it gets smaller, every old pixel has to count.
    let stretch = ratio.max(1.0);
    let share = |i: u32| {
        let middle = (i as f32 + 0.5) * ratio;
        let first = (middle - 2.0 * stretch).floor().max(0.0) as u32;
        let end = ((middle + 2.0 * stretch).ceil() as u32).clamp(first + 1, from);
        let mut weights: Vec<f32> = (first..end).map(|j| kernel((j as f32 + 0.5 - middle) / stretch)).collect();
        let sum: f32 = weights.iter().sum();
        weights.iter_mut().for_each(|w| *w /= sum);
        Share { first: first as usize, weights }
    };
    (0..to).map(share).collect()
}

fn byte(v: f32) -> u8 {
    // Conversions of floats stop at the limits by themselves.
    (v + 0.5) as u8
}

/// The picture in another size. It needs little more memory than the pictures
/// themselves, where the function of the image crate keeps four floats for every
/// pixel in between: more than a gigabyte for a long page.
pub fn resize(image: RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (old_w, old_h) = image.dimensions();
    let (w, h) = (w.max(1), h.max(1));
    if (old_w, old_h) == (w, h) || old_w == 0 || old_h == 0 {
        return image;
    }
    let row = w as usize * 4;
    let mut narrow = vec![0u8; row * old_h as usize];
    let columns = shares(old_w, w);
    for (from, to) in image.chunks_exact(old_w as usize * 4).zip(narrow.chunks_exact_mut(row)) {
        let from = from.as_chunks::<4>().0;
        for (share, pixel) in columns.iter().zip(to.as_chunks_mut::<4>().0) {
            let mut sum = [0f32; 4];
            for (p, weight) in from[share.first..].iter().zip(&share.weights) {
                (0..4).for_each(|c| sum[c] += p[c] as f32 * weight);
            }
            *pixel = sum.map(byte);
        }
    }
    drop(image);

    let mut out = RgbaImage::new(w, h);
    let mut sums = vec![0f32; row];
    for (share, to) in shares(old_h, h).iter().zip(out.chunks_exact_mut(row)) {
        sums.fill(0.0);
        for (from, weight) in narrow[share.first * row..].chunks_exact(row).zip(&share.weights) {
            sums.iter_mut().zip(from).for_each(|(sum, v)| *sum += *v as f32 * weight);
        }
        to.iter_mut().zip(&sums).for_each(|(v, sum)| *v = byte(*sum));
    }
    out
}

/// The picture as large as it fits into this size, with black around it.
pub fn fit(image: RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (old_w, old_h) = image.dimensions();
    let ratio = (w as f64 / old_w.max(1) as f64).min(h as f64 / old_h.max(1) as f64);
    let size = |old: u32, limit: u32| ((old as f64 * ratio).round() as u32).clamp(1, limit.max(1));
    let image = resize(image, size(old_w, w), size(old_h, h));
    if image.dimensions() == (w, h) {
        return image;
    }
    let mut out = RgbaImage::from_pixel(w, h, crate::output::rgb(0, 0, 0));
    let (x, y) = ((w - image.width()) / 2, (h - image.height()) / 2);
    image::imageops::replace(&mut out, &image, x as i64, y as i64);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::imageops::{self, FilterType};
    use image::Rgba;

    /// Letters are what matters most: thin dark lines on something light.
    fn page(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| match (x * 7 + y * 3) % 23 {
            0..4 => Rgba([20, 30, 60, 255]),
            _ if y % 17 == 0 => Rgba([200, 60, 30, 255]),
            _ => Rgba([250, (x % 200) as u8 + 40, 240, 255]),
        })
    }

    #[test]
    fn the_result_is_that_of_the_usual_filter() {
        let image = page(211, 134);
        for (w, h) in [(105, 67), (150, 95), (30, 19), (422, 268), (211, 60), (90, 134), (1, 1)] {
            let (ours, theirs) = (resize(image.clone(), w, h), imageops::resize(&image, w, h, FilterType::CatmullRom));
            assert_eq!(ours.dimensions(), (w, h));
            let off = ours.iter().zip(theirs.iter()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            // They cut off what exceeds the range only at the end.
            let mean =
                ours.iter().zip(theirs.iter()).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / ours.len() as f64;
            assert!(off <= 24 && mean < 0.8, "{w} × {h}: at most {off}, on average {mean}");
        }
    }

    #[test]
    fn pictures_fit_without_being_distorted() {
        let white = |w, h| RgbaImage::from_pixel(w, h, Rgba([255; 4]));
        let same = fit(page(40, 30), 40, 30);
        assert_eq!(same, page(40, 30));
        let wide = fit(white(200, 50), 100, 100);
        let lit = |image: &RgbaImage, x, y| image.get_pixel(x, y)[0] == 255;
        assert_eq!(wide.dimensions(), (100, 100));
        assert!(lit(&wide, 0, 38) && lit(&wide, 99, 61) && !lit(&wide, 50, 36) && !lit(&wide, 50, 63));
        let small = fit(white(10, 20), 100, 100);
        assert!(lit(&small, 26, 0) && lit(&small, 73, 99) && !lit(&small, 24, 50) && !lit(&small, 75, 50));
    }

    #[test]
    fn plain_colours_stay_as_they_are() {
        let color = Rgba([13, 130, 251, 200]);
        for (w, h) in [(7, 5), (90, 61), (333, 2)] {
            let out = resize(RgbaImage::from_pixel(64, 40, color), w, h);
            assert!(out.pixels().all(|p| *p == color), "{w} × {h}");
        }
    }
}
