//! Finds the edges around a point, to measure how large something is or how far apart.

use crate::{Rect, RgbaImage};

/// Neighbours may differ by this much in every channel, so that gradients and the noise
/// of compressed pictures are no edges. Faint lines still are.
const SMOOTH: u8 = 4;

/// How far one can go from the point to the left, right, up and down until the picture
/// changes. Stays inside `within`, of which the point has to be a part.
pub fn around(image: &RgbaImage, (x, y): (i32, i32), within: Rect) -> Option<Rect> {
    let within = within.intersect(&Rect::new(0, 0, image.width(), image.height()))?;
    if !within.contains(x, y) {
        return None;
    }
    let steps = |dx: i32, dy: i32| {
        let at = |n: i32| image.get_pixel((x + n * dx) as u32, (y + n * dy) as u32);
        let goes_on = |n: &i32| {
            let inside = within.contains(x + n * dx, y + n * dy);
            inside && (0..4).all(|c| at(*n)[c].abs_diff(at(n - 1)[c]) <= SMOOTH)
        };
        (1..).take_while(goes_on).count() as i32
    };
    let (left, right, up, down) = (steps(-1, 0), steps(1, 0), steps(0, -1), steps(0, 1));
    Some(Rect::new(x - left, y - up, (left + right + 1) as u32, (up + down + 1) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::rgb;

    fn page() -> RgbaImage {
        // A faint box at 20, 10 with a gradient in it and a dark line below.
        RgbaImage::from_fn(100, 60, |x, y| match () {
            _ if (20..70).contains(&x) && (10..40).contains(&y) => rgb(240, 240 - (x as u8 - 20) * 2, 240),
            _ if y == 50 => rgb(0, 0, 0),
            _ => rgb(247, 247, 247),
        })
    }

    #[test]
    fn it_ends_where_the_picture_changes() {
        let (page, all) = (page(), Rect::new(0, 0, 100, 60));
        assert_eq!(around(&page, (45, 20), all), Some(Rect::new(20, 10, 50, 30)));
        assert_eq!(around(&page, (20, 39), all), Some(Rect::new(20, 10, 50, 30)));
        // The gap between the box and the line, all the way across.
        assert_eq!(around(&page, (30, 45), all), Some(Rect::new(0, 40, 100, 10)));
        // On the line itself.
        assert_eq!(around(&page, (99, 50), all), Some(Rect::new(0, 50, 100, 1)));
    }

    #[test]
    fn it_stays_on_the_screen() {
        let page = page();
        assert_eq!(around(&page, (30, 45), Rect::new(10, 0, 40, 48)), Some(Rect::new(10, 40, 40, 8)));
        assert_eq!(around(&page, (99, 59), Rect::new(50, 0, 500, 500)), Some(Rect::new(50, 51, 50, 9)));
        for outside in [(100, 5), (5, 60), (-1, 5)] {
            assert_eq!(around(&page, outside, Rect::new(-10, -10, 500, 500)), None);
        }
        assert_eq!(around(&page, (5, 5), Rect::new(50, 0, 50, 60)), None);
    }
}
