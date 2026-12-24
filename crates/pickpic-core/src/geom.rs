use serde::{Deserialize, Serialize};

/// A pixel rectangle in virtual-desktop coordinates. The origin may be negative
/// when a monitor sits to the left of or above the primary one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    /// Builds the rectangle spanned by two pixels, both included.
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Self {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Self::new(x0, y0, (x1 - x0) as u32 + 1, (y1 - y0) as u32 + 1)
    }

    pub fn right(&self) -> i32 {
        self.x + self.w as i32
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h as i32
    }

    /// Length of the line between two opposite corners, and its angle from 0 to
    /// 90 degrees. A row or column of single pixels counts as a line without a
    /// width.
    pub fn diagonal(&self) -> (f64, f64) {
        let side = |v: u32| if v == 1 { 0.0 } else { v as f64 };
        let (w, h) = (side(self.w), side(self.h));
        (w.hypot(h), h.atan2(w).to_degrees())
    }

    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (r, b) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        (r > x && b > y).then(|| Rect::new(x, y, (r - x) as u32, (b - y) as u32))
    }

    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let (r, b) = (self.right().max(other.right()), self.bottom().max(other.bottom()));
        Rect::new(x, y, (r - x) as u32, (b - y) as u32)
    }

    pub fn translate(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// Moves the rectangle inside `bounds` without resizing it (unless it is
    /// larger than `bounds`).
    pub fn clamp_into(&self, bounds: &Rect) -> Rect {
        let (w, h) = (self.w.min(bounds.w), self.h.min(bounds.h));
        let x = self.x.clamp(bounds.x, bounds.right() - w as i32);
        let y = self.y.clamp(bounds.y, bounds.bottom() - h as i32);
        Rect::new(x, y, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_inclusive_and_order_independent() {
        let expected = Rect::new(-5, 2, 11, 4);
        assert_eq!(Rect::from_corners((-5, 2), (5, 5)), expected);
        assert_eq!(Rect::from_corners((5, 5), (-5, 2)), expected);
        assert_eq!(Rect::from_corners((3, 3), (3, 3)), Rect::new(3, 3, 1, 1));
    }

    #[test]
    fn diagonals_have_a_length_and_an_angle() {
        assert_eq!(Rect::new(7, 9, 300, 400).diagonal().0, 500.0);
        assert_eq!(Rect::new(0, 0, 50, 50).diagonal().1, 45.0);
        // A line one pixel wide is not slightly crooked.
        assert_eq!(Rect::new(0, 0, 300, 1).diagonal(), (300.0, 0.0));
        assert_eq!(Rect::new(0, 0, 1, 300).diagonal(), (300.0, 90.0));
        assert_eq!(Rect::new(0, 0, 1, 1).diagonal(), (0.0, 0.0));
    }

    #[test]
    fn intersect_and_union_handle_negative_origins() {
        let left = Rect::new(-1920, 0, 1920, 1080);
        let right = Rect::new(0, 0, 1280, 1024);
        assert_eq!(left.intersect(&right), None);
        assert_eq!(left.union(&right), Rect::new(-1920, 0, 3200, 1080));
        let span = Rect::new(-10, 10, 20, 20);
        assert_eq!(span.intersect(&left), Some(Rect::new(-10, 10, 10, 20)));
        assert_eq!(Rect::default().union(&right), right);
    }

    #[test]
    fn clamp_into_keeps_size_when_it_fits() {
        let bounds = Rect::new(0, 0, 100, 100);
        assert_eq!(Rect::new(90, -5, 20, 20).clamp_into(&bounds), Rect::new(80, 0, 20, 20));
        assert_eq!(Rect::new(0, 0, 500, 10).clamp_into(&bounds), Rect::new(0, 0, 100, 10));
    }
}
