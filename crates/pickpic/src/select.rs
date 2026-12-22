//! Behaviour of the region selector, independent of how it is drawn.

use pickpic_core::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    /// Moving the whole selection; the offset of the pointer inside it.
    Move { dx: i32, dy: i32 },
    /// Moving edges: -1 is left or top, 1 is right or bottom, 0 is neither.
    Resize { h: i8, v: i8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Hover,
    Drag { from: (i32, i32) },
    Adjust { rect: Rect, grab: Option<Grab> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Cancel,
    Done(Rect),
}

/// Where controls for a region fit without covering it: around it or, failing
/// that, on another monitor.
pub fn beside(region: Rect, (w, h): (u32, u32), monitors: &[Rect]) -> Option<Rect> {
    const GAP: i32 = 10;
    let home = monitors.iter().find(|m| m.contains(region.x + region.w as i32 / 2, region.y + region.h as i32 / 2))?;
    let around = [
        (region.x, region.bottom() + GAP),
        (region.x, region.y - GAP - h as i32),
        (region.right() + GAP, region.bottom() - h as i32),
        (region.x - GAP - w as i32, region.bottom() - h as i32),
    ];
    let elsewhere = monitors.iter().filter(|m| *m != home).map(|m| {
        let place = Rect::new(m.x + (m.w as i32 - w as i32) / 2, m.bottom() - h as i32 - 60, w, h);
        place.clamp_into(m)
    });
    let around = around.into_iter().map(|(x, y)| Rect::new(x, y, w, h).clamp_into(home));
    around.chain(elsewhere).find(|place| place.intersect(&region).is_none())
}

/// Movement below this many pixels is a click, not a drag.
const CLICK: i32 = 4;
/// How close to an edge counts as grabbing it.
const REACH: i32 = 8;

pub struct Selector {
    /// Monitors, used when a click hits no window.
    monitors: Vec<Rect>,
    /// Snap targets, topmost first.
    windows: Vec<Rect>,
    bounds: Rect,
    quick: bool,
    phase: Phase,
    pub pointer: (i32, i32),
}

impl Selector {
    pub fn new(monitors: Vec<Rect>, windows: Vec<Rect>, quick: bool, pointer: (i32, i32)) -> Self {
        let bounds = monitors.iter().fold(Rect::default(), |all, m| all.union(m));
        Self { monitors, windows, bounds, quick, phase: Phase::Hover, pointer }
    }

    /// What is currently highlighted.
    pub fn current(&self) -> Option<Rect> {
        match self.phase {
            Phase::Hover => self.target(),
            Phase::Drag { from } if self.is_click(from) => self.target(),
            Phase::Drag { from } => Rect::from_corners(from, self.pointer).intersect(&self.bounds),
            Phase::Adjust { rect, .. } => Some(rect),
        }
    }

    pub fn is_adjusting(&self) -> bool {
        matches!(self.phase, Phase::Adjust { .. })
    }

    pub fn is_dragging(&self) -> bool {
        matches!(self.phase, Phase::Drag { from } if !self.is_click(from))
    }

    fn is_click(&self, from: (i32, i32)) -> bool {
        (self.pointer.0 - from.0).abs() < CLICK && (self.pointer.1 - from.1).abs() < CLICK
    }

    fn target(&self) -> Option<Rect> {
        let (x, y) = self.pointer;
        let window = self.windows.iter().find(|w| w.contains(x, y));
        window.or_else(|| self.monitors.iter().find(|m| m.contains(x, y)))?.intersect(&self.bounds)
    }

    /// Edges of the selection under the pointer, as in [`Grab::Resize`].
    pub fn edges_at(&self, x: i32, y: i32) -> Option<(i8, i8)> {
        let Phase::Adjust { rect, .. } = self.phase else { return None };
        let near = |p: i32, low: i32, high: i32| match () {
            _ if (p - low).abs() <= REACH => -1,
            _ if (p - high).abs() <= REACH => 1,
            _ => 0,
        };
        let within =
            x >= rect.x - REACH && x <= rect.right() + REACH && y >= rect.y - REACH && y <= rect.bottom() + REACH;
        let edges = (near(x, rect.x, rect.right()), near(y, rect.y, rect.bottom()));
        (within && edges != (0, 0)).then_some(edges)
    }

    pub fn moved(&mut self, x: i32, y: i32) {
        self.pointer = (x, y);
        let bounds = self.bounds;
        let Phase::Adjust { rect, grab: Some(grab) } = &mut self.phase else { return };
        match grab {
            Grab::Move { dx, dy } => *rect = Rect::new(x - *dx, y - *dy, rect.w, rect.h).clamp_into(&bounds),
            Grab::Resize { h, v } => {
                let axis = |side: &mut i8, p: i32, low: i32, high: i32| {
                    let (low, high) = match *side {
                        -1 => (p, high),
                        1 => (low, p),
                        _ => return (low, high),
                    };
                    if low <= high {
                        (low, high)
                    } else {
                        // Dragged past the opposite edge: it takes over.
                        *side = -*side;
                        (high, low)
                    }
                };
                let (l, r) = axis(h, x, rect.x, rect.right());
                let (t, b) = axis(v, y, rect.y, rect.bottom());
                let resized = Rect::new(l, t, (r - l).max(1) as u32, (b - t).max(1) as u32);
                *rect = resized.intersect(&bounds).unwrap_or(*rect);
            }
        }
    }

    pub fn pressed(&mut self) {
        let (x, y) = self.pointer;
        let edges = self.edges_at(x, y);
        match &mut self.phase {
            Phase::Adjust { grab, .. } if edges.is_some() => {
                let (h, v) = edges.unwrap_or_default();
                *grab = Some(Grab::Resize { h, v });
            }
            Phase::Adjust { rect, grab } if rect.contains(x, y) => {
                *grab = Some(Grab::Move { dx: x - rect.x, dy: y - rect.y });
            }
            _ => self.phase = Phase::Drag { from: (x, y) },
        }
    }

    pub fn released(&mut self) -> Outcome {
        match &mut self.phase {
            Phase::Drag { .. } => match self.current() {
                Some(rect) if self.quick => Outcome::Done(rect),
                Some(rect) => {
                    self.phase = Phase::Adjust { rect, grab: None };
                    Outcome::Continue
                }
                None => {
                    self.phase = Phase::Hover;
                    Outcome::Continue
                }
            },
            Phase::Adjust { grab, .. } => {
                *grab = None;
                Outcome::Continue
            }
            Phase::Hover => Outcome::Continue,
        }
    }

    /// Escape or right click: steps back once, then cancels.
    pub fn back(&mut self) -> Outcome {
        if self.phase == Phase::Hover {
            return Outcome::Cancel;
        }
        self.phase = Phase::Hover;
        Outcome::Continue
    }

    pub fn confirm(&self) -> Outcome {
        self.current().map_or(Outcome::Continue, Outcome::Done)
    }

    /// Arrow keys: moves the selection, or its bottom right corner.
    pub fn nudge(&mut self, dx: i32, dy: i32, resize: bool) {
        let bounds = self.bounds;
        if let Phase::Adjust { rect, .. } = &mut self.phase {
            *rect = if resize {
                let (w, h) = ((rect.w as i32 + dx).max(1), (rect.h as i32 + dy).max(1));
                Rect::new(rect.x, rect.y, w as u32, h as u32).intersect(&bounds).unwrap_or(*rect)
            } else {
                rect.translate(dx, dy).clamp_into(&bounds)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Rect = Rect::new(-800, 0, 800, 600);
    const MAIN: Rect = Rect::new(0, 0, 1000, 800);
    const WINDOW: Rect = Rect::new(100, 100, 300, 200);

    fn selector(quick: bool) -> Selector {
        Selector::new(vec![MAIN, LEFT], vec![WINDOW, Rect::new(50, 50, 600, 500)], quick, (0, 0))
    }

    fn drag(s: &mut Selector, from: (i32, i32), to: (i32, i32)) -> Outcome {
        s.moved(from.0, from.1);
        s.pressed();
        s.moved(to.0, to.1);
        s.released()
    }

    #[test]
    fn controls_stay_out_of_the_region() {
        let monitors = [MAIN, LEFT];
        let size = (300, 40);
        assert_eq!(beside(Rect::new(100, 100, 400, 300), size, &monitors), Some(Rect::new(100, 410, 300, 40)));
        assert_eq!(beside(Rect::new(100, 100, 400, 690), size, &monitors), Some(Rect::new(100, 50, 300, 40)));
        assert_eq!(beside(Rect::new(0, 0, 500, 800), size, &monitors), Some(Rect::new(510, 760, 300, 40)));
        assert_eq!(beside(Rect::new(400, 0, 600, 800), size, &monitors), Some(Rect::new(90, 760, 300, 40)));
        // A browser that fills its monitor.
        let other = beside(MAIN, size, &monitors).unwrap();
        assert_eq!(LEFT.intersect(&other), Some(other));
        assert_eq!(beside(MAIN, size, &[MAIN]), None);
    }

    #[test]
    fn quick_drag_finishes_on_release_even_across_monitors() {
        let outcome = drag(&mut selector(true), (20, 30), (-9, 5));
        assert_eq!(outcome, Outcome::Done(Rect::new(-9, 5, 30, 26)));
    }

    #[test]
    fn click_takes_the_topmost_window_or_the_monitor() {
        assert_eq!(drag(&mut selector(true), (150, 150), (151, 152)), Outcome::Done(WINDOW));
        assert_eq!(drag(&mut selector(true), (900, 700), (900, 700)), Outcome::Done(MAIN));
        assert_eq!(drag(&mut selector(true), (-5, 5), (-5, 5)), Outcome::Done(LEFT));
    }

    #[test]
    fn adjust_mode_resizes_moves_and_confirms() {
        let mut s = selector(false);
        assert_eq!(drag(&mut s, (200, 200), (299, 299)), Outcome::Continue);
        assert_eq!(s.current(), Some(Rect::new(200, 200, 100, 100)));
        drag(&mut s, (300, 300), (350, 320));
        assert_eq!(s.current(), Some(Rect::new(200, 200, 150, 120)));
        drag(&mut s, (250, 250), (240, 260));
        assert_eq!(s.current(), Some(Rect::new(190, 210, 150, 120)));
        s.nudge(-10, 0, false);
        s.nudge(5, 5, true);
        assert_eq!(s.confirm(), Outcome::Done(Rect::new(180, 210, 155, 125)));
    }

    #[test]
    fn dragging_an_edge_past_the_other_flips_it() {
        let mut s = selector(false);
        drag(&mut s, (200, 200), (299, 299));
        s.moved(200, 250);
        s.pressed();
        s.moved(400, 250);
        s.moved(420, 250);
        s.released();
        assert_eq!(s.current(), Some(Rect::new(300, 200, 120, 100)));
    }

    #[test]
    fn the_selection_stays_on_screen() {
        let mut s = selector(false);
        drag(&mut s, (200, 200), (299, 299));
        drag(&mut s, (250, 250), (5000, 5000));
        assert_eq!(s.current(), Some(Rect::new(900, 700, 100, 100)));
    }

    #[test]
    fn back_steps_out_before_cancelling() {
        let mut s = selector(false);
        drag(&mut s, (200, 200), (299, 299));
        assert_eq!(s.back(), Outcome::Continue);
        assert_eq!(s.back(), Outcome::Cancel);
    }
}
