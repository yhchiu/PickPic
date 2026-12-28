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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Cancel,
    Done(Vec<Rect>),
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

fn edges_of(rect: Rect, x: i32, y: i32) -> Option<(i8, i8)> {
    let near = |p: i32, low: i32, high: i32| match () {
        _ if (p - low).abs() <= REACH => -1,
        _ if (p - high).abs() <= REACH => 1,
        _ => 0,
    };
    let within = x >= rect.x - REACH && x <= rect.right() + REACH && y >= rect.y - REACH && y <= rect.bottom() + REACH;
    let edges = (near(x, rect.x, rect.right()), near(y, rect.y, rect.bottom()));
    (within && edges != (0, 0)).then_some(edges)
}

/// Something a click selects, and what was found in it.
struct Surface {
    rect: Rect,
    parts: Vec<Rect>,
}

pub struct Selector {
    /// Topmost first, with the monitors behind all windows.
    surfaces: Vec<Surface>,
    /// How many of them are windows.
    windows: usize,
    /// Whether a click takes the smallest part at the pointer rather than the window.
    pub inside: bool,
    /// Whether the windows are unknown, so that they can only be found as parts of the
    /// monitor. Otherwise a click on the desktop takes all of it.
    pub blind: bool,
    /// The larger or smaller part that was asked for. Counts while the pointer is in it.
    chosen: Option<Rect>,
    /// What was found at the pointer, which goes before windows and monitors.
    pub found: Option<Rect>,
    bounds: Rect,
    /// Done with the first region, without adjusting it.
    pub quick: bool,
    /// Whether more than one region can be chosen.
    pub multiple: bool,
    /// Whether that is happening. Then every further region joins the others.
    adding: bool,
    /// Regions besides the current one. Empty while hovering.
    others: Vec<Rect>,
    /// Work has been put into the current region, so only a drag replaces it.
    pub settled: bool,
    /// The region before a new one is dragged.
    before: Option<Rect>,
    /// Whether the region was dragged from the lower left to the upper right, or
    /// back, rather than along the other diagonal.
    rising: bool,
    phase: Phase,
    pub pointer: (i32, i32),
}

impl Selector {
    pub fn new(monitors: Vec<Rect>, windows: Vec<Rect>, quick: bool, pointer: (i32, i32)) -> Self {
        let bounds = monitors.iter().fold(Rect::default(), |all, m| all.union(m));
        let count = windows.len();
        let surfaces = windows.into_iter().chain(monitors).map(|rect| Surface { rect, parts: Vec::new() });
        Self {
            surfaces: surfaces.collect(),
            windows: count,
            inside: false,
            blind: false,
            chosen: None,
            found: None,
            bounds,
            quick,
            multiple: false,
            adding: false,
            others: Vec::new(),
            settled: false,
            before: None,
            rising: false,
            phase: Phase::Hover,
            pointer,
        }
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

    /// All that are highlighted.
    pub fn regions(&self) -> Vec<Rect> {
        self.others.iter().copied().chain(self.current()).collect()
    }

    pub fn others(&self) -> &[Rect] {
        &self.others
    }

    pub fn is_adding(&self) -> bool {
        self.adding
    }

    pub fn is_adjusting(&self) -> bool {
        matches!(self.phase, Phase::Adjust { .. })
    }

    pub fn is_rising(&self) -> bool {
        self.rising
    }

    pub fn is_dragging(&self) -> bool {
        matches!(self.phase, Phase::Drag { from } if !self.is_click(from))
    }

    fn is_click(&self, from: (i32, i32)) -> bool {
        (self.pointer.0 - from.0).abs() < CLICK && (self.pointer.1 - from.1).abs() < CLICK
    }

    fn target(&self) -> Option<Rect> {
        if let Some(found) = self.found {
            return found.intersect(&self.bounds);
        }
        let (levels, whole, is_window) = self.levels();
        let usual = if self.inside && (is_window || self.blind) { 0 } else { whole };
        self.chosen.filter(|chosen| levels.contains(chosen)).or_else(|| levels.get(usual).copied())
    }

    /// What is at the pointer, from the smallest part to the window and the monitor, which
    /// of them is the window or, without one, the monitor, and whether it is a window.
    fn levels(&self) -> (Vec<Rect>, usize, bool) {
        let (x, y) = self.pointer;
        let mut at_pointer = self.surfaces.iter().enumerate().filter(|(_, surface)| surface.rect.contains(x, y));
        let Some((index, top)) = at_pointer.next() else { return (Vec::new(), 0, false) };
        let mut levels: Vec<Rect> = top.parts.iter().copied().filter(|part| part.contains(x, y)).collect();
        levels.sort_by_key(|part| part.w as u64 * part.h as u64);
        let whole = levels.len();
        // A click beside the regions chosen so far should not add everything.
        let whole_monitor = |index: usize| index < self.windows || self.others.is_empty();
        let monitor = at_pointer.find(|(index, _)| *index >= self.windows);
        for (index, surface) in [Some((index, top)), monitor].into_iter().flatten() {
            let visible = surface.rect.intersect(&self.bounds).filter(|_| whole_monitor(index));
            levels.extend(visible.filter(|visible| !levels.contains(visible)));
        }
        (levels, whole, index < self.windows)
    }

    /// Chooses something larger or smaller at the pointer. Returns whether there is any.
    pub fn resize_target(&mut self, larger: bool) -> bool {
        if self.phase != Phase::Hover || self.found.is_some() {
            return false;
        }
        let (levels, ..) = self.levels();
        let now = self.target().and_then(|target| levels.iter().position(|level| *level == target));
        let next = now.and_then(|now| if larger { now.checked_add(1) } else { now.checked_sub(1) });
        let next = next.and_then(|next| levels.get(next).copied());
        self.chosen = next.or(self.chosen);
        next.is_some()
    }

    /// Goes back to what a click usually takes.
    pub fn look_inside(&mut self, on: bool) {
        (self.inside, self.chosen) = (on, None);
    }

    /// Windows and monitors by their number, topmost first, with what is in front of each.
    pub fn surfaces(&self) -> Vec<(Rect, Vec<Rect>)> {
        let windows: Vec<Rect> = self.surfaces[..self.windows].iter().map(|surface| surface.rect).collect();
        let before = |index: usize| windows[..index.min(windows.len())].to_vec();
        self.surfaces.iter().enumerate().map(|(index, surface)| (surface.rect, before(index))).collect()
    }

    pub fn found_in(&mut self, surface: usize, parts: Vec<Rect>) {
        if let Some(surface) = self.surfaces.get_mut(surface) {
            surface.parts = parts;
        }
    }

    /// Edges of the selection under the pointer, as in [`Grab::Resize`].
    pub fn edges_at(&self, x: i32, y: i32) -> Option<(i8, i8)> {
        let Phase::Adjust { rect, .. } = self.phase else { return None };
        edges_of(rect, x, y)
    }

    pub fn moved(&mut self, x: i32, y: i32) {
        self.pointer = (x, y);
        // Elsewhere it is forgotten, so that coming back starts anew.
        self.chosen = self.chosen.filter(|chosen| self.levels().0.contains(chosen));
        if let Phase::Drag { from } = self.phase {
            self.rising = (x > from.0) != (y > from.1) && x != from.0 && y != from.1;
        }
        let bounds = self.bounds;
        let Phase::Adjust { rect, grab: Some(grab) } = &mut self.phase else { return };
        match grab {
            Grab::Move { dx, dy } => *rect = Rect::new(x - *dx, y - *dy, rect.w, rect.h).clamp_into(&bounds),
            Grab::Resize { h, v } => {
                let mut axis = |side: &mut i8, p: i32, low: i32, high: i32| {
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
                        self.rising = !self.rising;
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

    /// With `add`, which is the Ctrl key, a further region starts here.
    pub fn pressed(&mut self, add: bool) {
        let (x, y) = self.pointer;
        let add = add && self.multiple;
        self.adding |= add;
        if self.adding {
            let other = self.others.iter().position(|r| r.contains(x, y));
            if let Phase::Adjust { rect, .. } = &mut self.phase {
                let outside = !rect.contains(x, y) && edges_of(*rect, x, y).is_none();
                match other {
                    // Back to one of the others.
                    Some(other) if outside && !add => std::mem::swap(rect, &mut self.others[other]),
                    _ if outside || add => {
                        self.others.push(*rect);
                        self.phase = Phase::Drag { from: (x, y) };
                        return;
                    }
                    _ => {}
                }
            }
        }
        let edges = self.edges_at(x, y);
        match &mut self.phase {
            Phase::Adjust { grab, .. } if edges.is_some() => {
                let (h, v) = edges.unwrap_or_default();
                *grab = Some(Grab::Resize { h, v });
            }
            Phase::Adjust { rect, grab } if rect.contains(x, y) => {
                *grab = Some(Grab::Move { dx: x - rect.x, dy: y - rect.y });
            }
            _ => {
                self.before = if let Phase::Adjust { rect, .. } = self.phase { Some(rect) } else { None };
                self.phase = Phase::Drag { from: (x, y) };
            }
        }
    }

    pub fn released(&mut self) -> Outcome {
        if let (Some(rect), Phase::Drag { from }) = (self.before.take(), self.phase) {
            if self.settled && self.is_click(from) {
                self.phase = Phase::Adjust { rect, grab: None };
                return Outcome::Continue;
            }
        }
        match &mut self.phase {
            Phase::Drag { .. } => match self.current() {
                Some(rect) if self.quick && !self.adding => Outcome::Done(vec![rect]),
                Some(rect) => {
                    // The same window again.
                    self.others.retain(|other| *other != rect);
                    self.phase = Phase::Adjust { rect, grab: None };
                    Outcome::Continue
                }
                None => {
                    self.drop_current();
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
        self.drop_current();
        Outcome::Continue
    }

    /// Goes back to the region before, if there is one.
    fn drop_current(&mut self) {
        self.phase = match self.others.pop() {
            Some(rect) => Phase::Adjust { rect, grab: None },
            None => Phase::Hover,
        };
        self.adding &= self.phase != Phase::Hover;
    }

    /// A double click, which finishes on the current region.
    pub fn double_clicked(&self) -> Outcome {
        match self.phase {
            Phase::Adjust { rect, .. } if rect.contains(self.pointer.0, self.pointer.1) => self.confirm(),
            _ => Outcome::Continue,
        }
    }

    pub fn confirm(&self) -> Outcome {
        let regions = self.regions();
        if regions.is_empty() {
            Outcome::Continue
        } else {
            Outcome::Done(regions)
        }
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
        drag_with(s, false, from, to)
    }

    fn drag_with(s: &mut Selector, ctrl: bool, from: (i32, i32), to: (i32, i32)) -> Outcome {
        s.moved(from.0, from.1);
        s.pressed(ctrl);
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
        assert_eq!(outcome, Outcome::Done(vec![Rect::new(-9, 5, 30, 26)]));
    }

    #[test]
    fn click_takes_the_topmost_window_or_the_monitor() {
        assert_eq!(drag(&mut selector(true), (150, 150), (151, 152)), Outcome::Done(vec![WINDOW]));
        assert_eq!(drag(&mut selector(true), (900, 700), (900, 700)), Outcome::Done(vec![MAIN]));
        assert_eq!(drag(&mut selector(true), (-5, 5), (-5, 5)), Outcome::Done(vec![LEFT]));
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
        assert_eq!(s.confirm(), Outcome::Done(vec![Rect::new(180, 210, 155, 125)]));
    }

    #[test]
    fn a_stray_click_does_not_replace_a_settled_region() {
        let mut s = selector(false);
        drag(&mut s, (600, 600), (699, 699));
        let chosen = s.current();
        s.settled = true;
        drag(&mut s, (150, 150), (151, 151));
        assert_eq!(s.current(), chosen);
        drag(&mut s, (150, 150), (189, 189));
        assert_eq!(s.current(), Some(Rect::new(150, 150, 40, 40)));
        s.settled = false;
        drag(&mut s, (110, 110), (111, 111));
        assert_eq!(s.current(), Some(WINDOW));
    }

    #[test]
    fn dragging_an_edge_past_the_other_flips_it() {
        let mut s = selector(false);
        drag(&mut s, (200, 200), (299, 299));
        s.moved(200, 250);
        s.pressed(false);
        s.moved(400, 250);
        s.moved(420, 250);
        s.released();
        assert_eq!(s.current(), Some(Rect::new(300, 200, 120, 100)));
    }

    #[test]
    fn knows_along_which_diagonal_the_mouse_went() {
        let mut s = selector(false);
        for (from, to, rising) in [
            ((200, 200), (299, 299), false),
            ((299, 299), (200, 200), false),
            ((600, 299), (699, 200), true),
            ((299, 600), (200, 699), true),
            ((800, 200), (899, 200), false),
        ] {
            drag(&mut s, from, to);
            assert_eq!(s.is_rising(), rising, "{from:?} to {to:?}");
        }
        drag(&mut s, (200, 600), (299, 699));
        // The right edge past the left one mirrors it, the corner past both does not.
        drag(&mut s, (300, 650), (100, 650));
        assert!(s.is_rising());
        drag(&mut s, (100, 600), (400, 780));
        assert!(s.is_rising());
    }

    #[test]
    fn the_selection_stays_on_screen() {
        let mut s = selector(false);
        drag(&mut s, (200, 200), (299, 299));
        drag(&mut s, (250, 250), (5000, 5000));
        assert_eq!(s.current(), Some(Rect::new(900, 700, 100, 100)));
    }

    #[test]
    fn a_click_takes_the_smallest_part_and_the_wheel_goes_further() {
        let mut s = selector(true);
        let (panel, button) = (Rect::new(120, 120, 200, 100), Rect::new(140, 140, 60, 30));
        s.found_in(0, vec![panel, button]);
        // Of the window behind, which does not matter here.
        s.found_in(1, vec![Rect::new(145, 145, 10, 10)]);
        s.moved(150, 150);
        assert_eq!(s.current(), Some(WINDOW));
        s.look_inside(true);
        assert_eq!(s.current(), Some(button));
        let mut seen = Vec::new();
        while s.resize_target(true) {
            seen.push(s.current().unwrap());
        }
        assert_eq!(seen, [panel, WINDOW, MAIN]);
        assert!(s.resize_target(false) && s.resize_target(false));
        // It stays while the pointer is in it, also over something smaller.
        s.moved(125, 125);
        s.moved(150, 150);
        assert_eq!(s.current(), Some(panel));
        s.moved(110, 110);
        assert_eq!(s.current(), Some(WINDOW));
        s.moved(150, 150);
        assert_eq!(s.current(), Some(button));
        // A click takes it; nothing changes while a region is adjusted.
        s.quick = false;
        drag(&mut s, (150, 150), (151, 151));
        assert!(!s.resize_target(true));
        assert_eq!(s.confirm(), Outcome::Done(vec![button]));
    }

    #[test]
    fn windows_come_first_where_they_are_usual() {
        let mut s = selector(true);
        let panel = Rect::new(120, 120, 200, 100);
        s.found_in(0, vec![panel]);
        s.moved(150, 150);
        assert!(s.resize_target(false));
        assert_eq!(s.current(), Some(panel));
        assert!(!s.resize_target(false));
        // Without a window the monitor has parts of its own.
        s.found_in(2, vec![Rect::new(800, 600, 50, 50)]);
        s.moved(810, 610);
        assert_eq!(s.current(), Some(MAIN));
        assert!(s.resize_target(false));
        assert_eq!(s.current(), Some(Rect::new(800, 600, 50, 50)));
        // Also if parts come first, unless no windows are known.
        s.look_inside(true);
        assert_eq!(s.current(), Some(MAIN));
        s.blind = true;
        assert_eq!(s.current(), Some(Rect::new(800, 600, 50, 50)));
        let surfaces = s.surfaces();
        assert_eq!((surfaces.len(), surfaces[0].1.len(), surfaces[1].1[0], surfaces[3].1.len()), (4, 0, WINDOW, 2));
    }

    #[test]
    fn what_was_found_goes_before_windows() {
        let mut s = selector(false);
        let found = Rect::new(120, 130, 50, 40);
        s.found = Some(found);
        s.moved(125, 135);
        assert_eq!(s.current(), Some(found));
        s.pressed(false);
        assert_eq!(s.released(), Outcome::Continue);
        // Taken by the click, whatever is found later.
        s.found = Some(WINDOW);
        assert_eq!(s.current(), Some(found));
        assert_eq!(s.confirm(), Outcome::Done(vec![found]));
        // A drag measures freely.
        s.back();
        drag(&mut s, (200, 200), (300, 250));
        assert_eq!(s.current().map(|r| (r.x, r.y)), Some((200, 200)));
    }

    #[test]
    fn ctrl_adds_regions() {
        let mut s = selector(true);
        s.multiple = true;
        let (a, b, c) = (Rect::new(600, 600, 50, 50), Rect::new(700, 100, 30, 40), Rect::new(10, 700, 20, 20));
        assert_eq!(drag_with(&mut s, true, (600, 600), (649, 649)), Outcome::Continue);
        // Once that has begun, forgetting the key does no harm.
        assert_eq!(drag(&mut s, (700, 100), (729, 139)), Outcome::Continue);
        assert_eq!(s.confirm(), Outcome::Done(vec![a, b]));
        // The first one can still be moved.
        drag(&mut s, (620, 620), (630, 620));
        assert_eq!(s.current(), Some(a.translate(10, 0)));
        assert_eq!(s.others(), [b]);
        // With the key even a place inside it starts another.
        drag_with(&mut s, true, (640, 620), (660, 660));
        assert_eq!(s.others().len(), 2);
        s.back();
        drag(&mut s, (10, 700), (29, 719));
        assert_eq!(s.confirm(), Outcome::Done(vec![b, a.translate(10, 0), c]));
        // A window counts once, however often it is clicked.
        drag(&mut s, (150, 150), (150, 150));
        drag_with(&mut s, true, (150, 150), (150, 150));
        assert_eq!((s.current(), s.others().len()), (Some(WINDOW), 3));
        // A click on nothing changes nothing.
        drag(&mut s, (900, 20), (900, 20));
        assert_eq!((s.current(), s.others().len(), s.double_clicked()), (Some(WINDOW), 3, Outcome::Continue));
        for left in [2, 1, 0] {
            assert_eq!(s.back(), Outcome::Continue);
            assert_eq!(s.others().len(), left);
        }
        assert_eq!((s.back(), s.is_adding()), (Outcome::Continue, false));
        assert_eq!(s.back(), Outcome::Cancel);
    }

    #[test]
    fn only_one_region_where_more_make_no_sense() {
        assert_eq!(drag_with(&mut selector(true), true, (150, 150), (151, 152)), Outcome::Done(vec![WINDOW]));
        let mut s = selector(false);
        drag_with(&mut s, true, (200, 200), (299, 299));
        drag_with(&mut s, true, (500, 500), (599, 599));
        assert_eq!(s.confirm(), Outcome::Done(vec![Rect::new(500, 500, 100, 100)]));
    }

    #[test]
    fn back_steps_out_before_cancelling() {
        let mut s = selector(false);
        drag(&mut s, (200, 200), (299, 299));
        assert_eq!(s.back(), Outcome::Continue);
        assert_eq!(s.back(), Outcome::Cancel);
    }
}
