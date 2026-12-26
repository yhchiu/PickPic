//! What the editor shows: the picture as it is, or with its image effects. Those
//! are worked out by a thread, so that drawing stays fluent on large pictures.

use super::annotator::Annotator;
use crate::app::{Command, Proxy};
use crate::gui::Cx;
use pickpic_core::naming::Context;
use pickpic_core::preset::{Placement, Preset};
use pickpic_core::RgbaImage;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::window::WindowId;

/// How long to wait for the first result, rather than show the picture without effects
/// for a moment.
const PATIENCE: Duration = Duration::from_millis(200);

/// What was asked for: which state of the picture, its size, and the effects.
#[derive(Clone, PartialEq)]
struct Wanted {
    revision: u64,
    size: (u32, u32),
    /// `None` for the picture as it is.
    preset: Option<Preset>,
}

impl Wanted {
    /// Whether everything is at the same place in both.
    fn lies_like(&self, other: &Self) -> bool {
        self.size == other.size && self.preset == other.preset
    }
}

struct Job {
    wanted: Wanted,
    picture: RgbaImage,
    context: Context,
}

struct Worker {
    jobs: Sender<Job>,
    answers: Receiver<(Wanted, Result<RgbaImage, String>)>,
    /// There is one job at a time: pictures are too large to pile up.
    busy: bool,
}

impl Worker {
    /// Ends when it is dropped.
    fn start(proxy: Proxy, window: WindowId) -> Self {
        let (jobs, todo) = channel::<Job>();
        let (done, answers) = channel();
        std::thread::spawn(move || {
            for Job { wanted, picture, context } in todo {
                let preset = wanted.preset.clone().unwrap_or_default();
                let begun = Instant::now();
                let result = preset.draw(picture, &context).map_err(|e| format!("{e:#}"));
                log::debug!("the effects took {} ms", begun.elapsed().as_millis());
                if done.send((wanted, result)).is_err() {
                    return;
                }
                let _ = proxy.send_event(Command::Redraw(window));
            }
        });
        Self { jobs, answers, busy: false }
    }
}

/// The picture on display.
pub struct Live {
    /// Number of the picture for painting.
    id: u64,
    worker: Option<Worker>,
    asked: Option<Wanted>,
    shown: Option<Wanted>,
    placement: Placement,
    /// Whether something could be seen through it.
    transparent: bool,
    /// Why the effects cannot be shown.
    failure: Option<String>,
}

impl Live {
    pub fn new(id: u64) -> Self {
        let placement = Placement::plain((1, 1));
        Self { id, worker: None, asked: None, shown: None, placement, transparent: false, failure: None }
    }

    /// Where the picture without effects is in the one on display.
    pub fn placement(&self) -> Placement {
        self.placement
    }

    pub fn is_transparent(&self) -> bool {
        self.transparent
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Shows the latest state of the picture, or asks for it. With effects, that may
    /// take a moment, and then happens by itself.
    pub fn refresh(
        &mut self,
        notes: &mut Annotator,
        preset: Option<&Preset>,
        context: impl FnOnce((u32, u32)) -> Context,
        cx: &mut Cx,
    ) {
        let wanted = Wanted { revision: notes.revision(), size: notes.size(), preset: preset.cloned() };
        if wanted.preset.is_none() {
            (self.asked, self.failure) = (None, None);
            return self.show_plain(wanted, notes, cx);
        }
        let worker = self.worker.get_or_insert_with(|| Worker::start(cx.shared.proxy.clone(), cx.window.id()));
        let mut answer = worker.answers.try_recv().ok();
        worker.busy &= answer.is_none();
        if !worker.busy && self.asked.as_ref() != Some(&wanted) {
            let job = Job { wanted: wanted.clone(), picture: notes.render(), context: context(wanted.size) };
            worker.busy = worker.jobs.send(job).is_ok();
            self.asked = Some(wanted.clone());
        }
        // What is on display may stay until there is something newer, as the placement
        // belongs to it. Only cropping and the like move everything.
        let shown = self.shown.as_ref().filter(|shown| shown.size == wanted.size).map(|shown| shown.revision);
        let is_news = |answered: &Wanted| answered.size == wanted.size && shown.is_none_or(|n| n <= answered.revision);
        if shown.is_none() && worker.busy && !answer.as_ref().is_some_and(|(answered, _)| is_news(answered)) {
            if let Ok(late) = worker.answers.recv_timeout(PATIENCE) {
                (answer, worker.busy) = (Some(late), false);
            }
        }
        let plain = Wanted { preset: None, ..wanted.clone() };
        match answer.filter(|(answered, _)| is_news(answered)) {
            Some((answered, Ok(picture))) => {
                let (w, h) = answered.size;
                self.placement = answered.preset.as_ref().map_or(Placement::plain((w, h)), |p| p.placement(w, h));
                self.transparent = picture.pixels().any(|p| p[3] != 255);
                cx.pictures.set(self.id, Arc::new(picture));
                (self.shown, self.failure) = (Some(answered), None);
            }
            Some((_, Err(reason))) => {
                self.failure = Some(reason);
                self.show_plain(plain, notes, cx);
            }
            None if shown.is_some() => {}
            None => self.show_plain(plain, notes, cx),
        }
    }

    fn show_plain(&mut self, wanted: Wanted, notes: &mut Annotator, cx: &mut Cx) {
        if self.shown.as_ref() == Some(&wanted) {
            return;
        }
        let picture = notes.render();
        // Drawing on a picture without holes makes none.
        if !self.shown.as_ref().is_some_and(|shown| shown.lies_like(&wanted)) || self.transparent {
            self.transparent = picture.pixels().any(|p| p[3] != 255);
        }
        self.placement = Placement::plain(wanted.size);
        cx.pictures.set(self.id, Arc::new(picture));
        self.shown = Some(wanted);
    }
}
