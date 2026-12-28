//! Looks for the parts of all windows on the frozen desktop while the selection is
//! already open. On a large screen that takes a moment.

use crate::app::{Command, Proxy};
use pickpic_core::{parts, Rect};
use pickpic_platform::Desktop;
use std::sync::mpsc::{channel, Receiver};

/// A window or monitor by its number, and what is in front of it.
type Surface = (usize, Rect, Vec<Rect>);

pub struct Inside {
    proxy: Proxy,
    /// Of each monitor.
    scales: Vec<f32>,
    /// Exists once the search has begun. It ends when this is dropped.
    results: Option<Receiver<(usize, Vec<Rect>)>>,
}

impl Inside {
    pub fn new(proxy: Proxy, scales: Vec<f32>) -> Self {
        Self { proxy, scales, results: None }
    }

    /// Begins with the surface at the pointer, if that has not happened yet.
    pub fn search(&mut self, desktop: &Desktop, surfaces: Vec<(Rect, Vec<Rect>)>, pointer: (i32, i32)) {
        if self.results.is_some() {
            return;
        }
        let (sender, receiver) = channel();
        self.results = Some(receiver);
        let (image, area, proxy) = (desktop.image.clone(), desktop.area, self.proxy.clone());
        let monitors = desktop.monitors.iter().map(|monitor| monitor.rect);
        let scales: Vec<(Rect, f32)> = monitors.zip(self.scales.iter().copied()).collect();
        let jobs = in_order(surfaces, pointer);
        let run = move || {
            for (index, rect, hidden) in jobs {
                let to_picture = |rect: Rect| rect.translate(-area.x, -area.y);
                let hidden: Vec<Rect> = hidden.into_iter().map(to_picture).collect();
                let found = parts::find(&image, to_picture(rect), &hidden, scale_at(&scales, rect));
                let found = found.into_iter().map(|part| part.translate(area.x, area.y)).collect();
                if sender.send((index, found)).is_err() {
                    return;
                }
                let _ = proxy.send_event(Command::PartsFound);
            }
        };
        if let Err(e) = std::thread::Builder::new().name("parts".into()).spawn(run) {
            log::error!("cannot look for the parts of windows: {e}");
        }
    }

    /// What has been found since the last time.
    pub fn results(&self) -> impl Iterator<Item = (usize, Vec<Rect>)> + '_ {
        self.results.iter().flat_map(Receiver::try_iter)
    }
}

/// Without those that cannot be seen.
fn in_order(surfaces: Vec<(Rect, Vec<Rect>)>, (x, y): (i32, i32)) -> Vec<Surface> {
    let numbered = surfaces.into_iter().enumerate().map(|(index, (rect, hidden))| (index, rect, hidden));
    let mut jobs: Vec<Surface> =
        numbered.filter(|(_, rect, hidden)| !hidden.iter().any(|front| rect.intersect(front) == Some(*rect))).collect();
    if let Some(first) = jobs.iter().position(|(_, rect, _)| rect.contains(x, y)) {
        jobs[..=first].rotate_right(1);
    }
    jobs
}

/// Of the monitor with the middle of this window.
fn scale_at(scales: &[(Rect, f32)], rect: Rect) -> f32 {
    let (x, y) = (rect.x + rect.w as i32 / 2, rect.y + rect.h as i32 / 2);
    let monitor = scales.iter().find(|(monitor, _)| monitor.contains(x, y)).or(scales.first());
    monitor.map_or(1.0, |(_, scale)| *scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_at_the_pointer_comes_first_and_covered_ones_not_at_all() {
        let (small, large) = (Rect::new(10, 10, 100, 100), Rect::new(0, 0, 400, 300));
        let (beneath, monitor) = (Rect::new(20, 20, 50, 50), Rect::new(0, 0, 800, 600));
        let surfaces = vec![
            (small, vec![]),
            (large, vec![small]),
            (beneath, vec![small, large]),
            (monitor, vec![small, large, beneath]),
        ];
        let order = |pointer| in_order(surfaces.clone(), pointer).iter().map(|job| job.0).collect::<Vec<_>>();
        assert_eq!(order((15, 15)), [0, 1, 3]);
        assert_eq!(order((300, 200)), [1, 0, 3]);
        assert_eq!(order((700, 500)), [3, 0, 1]);
    }

    #[test]
    fn each_window_has_the_scale_of_its_monitor() {
        let scales = [(Rect::new(0, 0, 100, 100), 1.0), (Rect::new(100, 0, 200, 200), 2.0)];
        assert_eq!(scale_at(&scales, Rect::new(80, 0, 100, 50)), 2.0);
        assert_eq!(scale_at(&scales, Rect::new(-10, 0, 100, 50)), 1.0);
        assert_eq!(scale_at(&scales, Rect::new(900, 0, 100, 50)), 1.0);
        assert_eq!(scale_at(&[], Rect::new(0, 0, 100, 50)), 1.0);
    }
}
