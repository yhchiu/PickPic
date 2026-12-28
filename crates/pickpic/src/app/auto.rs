//! Captures at regular intervals, which go on beside everything else.

use super::uploads::Next;
use super::{App, Command};
use crate::tasks::{Destination, Meta};
use crate::views::small::Toast;
use anyhow::{Context as _, Result};
use pickpic_core::config::{Action, AfterCapture, Trigger, Workflow};
use pickpic_core::i18n::t;
use pickpic_core::schedule::{has_changed, Schedule};
use pickpic_core::server::{Problem, Server};
use pickpic_core::{Rect, RgbaImage};
use pickpic_platform::{Desktop, Screen};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event_loop::ActiveEventLoop;

/// Automatic captures in progress.
pub struct Auto {
    /// Tells apart what belongs to an earlier run.
    run: u32,
    action: Action,
    workflow: Option<Arc<Workflow>>,
    /// Chosen at the start, if the action needs any.
    regions: Vec<Rect>,
    pub schedule: Schedule,
    /// As they were on the screen, for telling whether there is anything new: the last
    /// one that was kept, and the one being worked on.
    kept: Option<Arc<RgbaImage>>,
    current: Option<Arc<RgbaImage>>,
    /// Why the last capture failed. Only the first failure in a row is reported.
    pub failure: Option<String>,
    folder: Option<PathBuf>,
}

/// "90 s" or "2 h 30 min", as exact as it was set.
pub fn spoken(seconds: u32) -> String {
    let units = [(3600, t("h", "小時")), (60, t("min", "分")), (1, t("s", "秒"))];
    let mut left = seconds;
    let mut parts = Vec::new();
    for (size, unit) in units {
        if left >= size {
            parts.push(format!("{} {unit}", left / size));
            left %= size;
        }
    }
    parts.join(" ")
}

/// "3 without changes".
pub fn nothing_new(count: u32) -> String {
    format!("{}{count} {}", t("", "略過 "), t("without changes skipped", "張沒變化的"))
}

impl App {
    /// Starts them, or ends those in progress.
    pub(super) fn toggle_auto(&mut self, target: &ActiveEventLoop, hide: bool) {
        if self.shared.auto.is_some() {
            return self.stop_auto(target);
        }
        if self.preparing.take().is_some() {
            let title = t("Auto capture was not started", "自動擷取未開始");
            return self.show_toast(target, Toast::new(title, ""));
        }
        if self.adopt_auto(target).is_none() {
            return;
        }
        self.auto_runs += 1;
        let number = self.auto_runs;
        self.preparing = Some(number);
        let settings = self.active_settings();
        let destination = settings.after_capture.unattended().upload.then(|| self.shared.destination(&settings.upload));
        if let Some(Ok(Destination::Server(server))) = destination {
            // Later nobody may be there to answer its questions.
            self.show_toast(target, Toast::new(t("Connecting…", "連線中…"), server.name.clone()));
            return self.log_in_for_auto(*server, number, hide);
        }
        self.launch_auto(target, number, hide);
    }

    /// What to do every time, unless that is impossible now.
    fn adopt_auto(&mut self, target: &ActiveEventLoop) -> Option<Action> {
        // A recording or another capture still needs the settings it began with.
        if self.job.is_some() || self.is_choosing() {
            log::info!("auto capture cannot start now");
            return None;
        }
        let action = self.adopt(target, self.shared.settings.auto_trigger())?;
        if !action.repeats() {
            let text = t("This cannot be done automatically:", "這個動作不能自動執行：");
            self.fail(target, format!("{text} {}", action.label()));
            return None;
        }
        Some(action)
    }

    /// Answers with [`Command::AutoLoggedIn`].
    pub(super) fn log_in_for_auto(&mut self, server: Server, number: u32, hide: bool) {
        let (secrets, proxy) = (self.shared.secrets.clone(), self.shared.proxy.clone());
        std::thread::spawn(move || {
            let result = secrets.using(&server, true, |password| server.log_in(password));
            let _ = proxy.send_event(Command::AutoLoggedIn(number, hide, server.into(), result));
        });
    }

    pub(super) fn auto_logged_in(
        &mut self,
        target: &ActiveEventLoop,
        number: u32,
        hide: bool,
        server: Server,
        result: Result<()>,
    ) {
        if self.preparing != Some(number) {
            return;
        }
        if let Err(e) = result {
            if let Some(problem) = e.downcast_ref::<Problem>() {
                return self.ask(target, server, problem.clone(), Next::Auto(number, hide));
            }
            // It may work later, and until then the files are kept.
            log::warn!("{}: {e:#}", server.name);
        }
        self.launch_auto(target, number, hide);
    }

    pub(super) fn launch_auto(&mut self, target: &ActiveEventLoop, number: u32, hide: bool) {
        if self.preparing != Some(number) {
            return;
        }
        self.preparing = None;
        let Some(action) = self.adopt_auto(target) else { return };
        if hide {
            // It stays within reach in the task bar, as there may be no tray.
            self.hide_main(true);
        }
        match action {
            Action::LastRegion if !self.last_region.is_empty() => self.start_auto(self.last_region.clone()),
            Action::Region | Action::LastRegion => {
                let delay = Duration::from_millis(if hide { 250 } else { 0 });
                self.pending = Some((Instant::now() + delay, Action::AutoCapture));
            }
            _ => self.start_auto(Vec::new()),
        }
    }

    /// With the regions that were chosen for it.
    pub(super) fn start_auto(&mut self, regions: Vec<Rect>) {
        self.main_hidden = false;
        self.auto_runs += 1;
        let settings = &self.shared.settings.auto_capture;
        let workflow = self.workflow.clone();
        let action = workflow.as_ref().map_or(settings.action, |w| w.action);
        // Until then the windows of this program are out of the picture.
        let start = Instant::now() + Duration::from_millis(400);
        let interval = Duration::from_secs(settings.interval_seconds as u64);
        let schedule = Schedule::new(start, interval, settings.limit);
        log::info!("auto capture of {} every {} s", action.id(), settings.interval_seconds);
        self.shared.auto = Some(Auto {
            run: self.auto_runs,
            action,
            workflow,
            regions,
            schedule,
            kept: None,
            current: None,
            failure: None,
            folder: None,
        });
        self.redraw_main();
    }

    fn stop_auto(&mut self, target: &ActiveEventLoop) {
        let Some(auto) = self.shared.auto.take() else { return };
        let (taken, failed, skipped) = (auto.schedule.taken(), auto.schedule.failed(), auto.schedule.skipped());
        log::info!("auto capture ended: {taken} taken, {failed} failed, {skipped} skipped");
        let mut detail = format!("{taken} {}", t("pictures", "張圖片"));
        if skipped > 0 {
            detail += &format!(" · {}", nothing_new(skipped));
        }
        if failed > 0 {
            detail += &format!(" · {failed} {}", t("failed", "次失敗"));
        }
        if let Some(failure) = auto.failure {
            detail += &format!(" · {failure}");
        }
        let toast = Toast::new(t("Auto capture ended", "自動擷取已結束"), detail);
        self.show_toast(target, Toast { target: auto.folder, ..toast });
        self.redraw_main();
    }

    /// Takes the next one if it is time. Returns when to look again.
    pub(super) fn tick_auto(&mut self, now: Instant) -> Option<Instant> {
        // The screen shows the selection instead of what is wanted.
        if self.is_choosing() {
            return None;
        }
        let auto = self.shared.auto.as_mut()?;
        let due = auto.schedule.due()?;
        if due > now {
            return Some(due);
        }
        auto.schedule.begin();
        let run = auto.run;
        let cursor = self.shared.settings.with(auto.workflow.as_deref()).capture.include_cursor;
        let covered = self.clear_corner();
        let proxy = self.shared.proxy.clone();
        std::thread::spawn(move || {
            if covered {
                // What was below it has to be painted again.
                std::thread::sleep(Duration::from_millis(150));
            }
            let desktop = Screen::open().and_then(|s| s.desktop(cursor)).map(Box::new);
            let _ = proxy.send_event(Command::AutoCaptured(run, desktop));
        });
        None
    }

    pub(super) fn auto_captured(&mut self, target: &ActiveEventLoop, run: u32, desktop: Result<Box<Desktop>>) {
        let Some(auto) = self.shared.auto.as_mut().filter(|auto| auto.run == run) else { return };
        let picture = desktop.and_then(|desktop| Ok((auto.picture(&desktop)?, desktop)));
        let (image, desktop) = match picture {
            Ok(picture) => picture,
            Err(e) => return self.auto_done(target, run, None, Some(format!("{e:#}"))),
        };
        let image = Arc::new(image);
        let settings = &self.shared.settings.auto_capture;
        if settings.skip_unchanged {
            if auto.kept.as_ref().is_some_and(|kept| !has_changed(kept, &image, settings.ignored_percent)) {
                auto.schedule.skip(Instant::now());
                return self.redraw_main();
            }
            auto.current = Some(image.clone());
        }
        let window = desktop.active.as_ref();
        let meta = Meta {
            title: window.map(|w| w.title.clone()).unwrap_or_default(),
            process: window.map(|w| w.process.clone()).unwrap_or_default(),
            workflow: auto.workflow.clone(),
            fresh: true,
            auto: Some(run),
            ..Meta::default()
        };
        let tasks: AfterCapture = self.shared.settings.with(auto.workflow.as_deref()).after_capture.unattended();
        self.finish(target, image, meta, tasks);
    }

    /// One of them is through with everything, and was saved to `path`.
    pub(super) fn auto_done(
        &mut self,
        target: &ActiveEventLoop,
        run: u32,
        path: Option<PathBuf>,
        failure: Option<String>,
    ) {
        let Some(auto) = self.shared.auto.as_mut().filter(|auto| auto.run == run) else {
            return failure.into_iter().for_each(|failure| self.fail(target, failure));
        };
        auto.schedule.end(Instant::now(), path.is_some());
        if let Some(current) = auto.current.take().filter(|_| path.is_some()) {
            auto.kept = Some(current);
        }
        auto.folder = path.and_then(|path| path.parent().map(ToOwned::to_owned)).or(auto.folder.take());
        let news = auto.failure.is_none();
        auto.failure.clone_from(&failure);
        let first = auto.schedule.taken() + auto.schedule.failed() == 1;
        let (finished, interval) = (auto.schedule.is_finished(), auto.schedule.interval());
        match failure {
            Some(failure) if news => self.fail(target, failure),
            Some(failure) => log::warn!("auto capture: {failure}"),
            None if first && !finished => {
                let every = spoken(interval.as_secs() as u32);
                let hint = t("Start it again to stop", "再執行一次即可停止");
                let detail = format!("{} {every} · {hint}", t("Every", "每隔"));
                self.show_toast(target, Toast::new(t("Auto capture is running", "自動擷取進行中"), detail));
            }
            None => {}
        }
        if finished {
            self.stop_auto(target);
        }
        self.redraw_main();
    }
}

impl Auto {
    fn picture(&self, desktop: &Desktop) -> Result<RgbaImage> {
        let parts = match self.action {
            Action::Fullscreen => vec![desktop.area],
            Action::Monitor => desktop.current_monitor().map(|m| m.rect).into_iter().collect(),
            Action::Window => {
                let none = || t("There is no active window to capture", "找不到作用中的視窗");
                vec![desktop.active.as_ref().with_context(none)?.rect]
            }
            _ => self.regions.clone(),
        };
        desktop.gather(&parts).with_context(|| t("The region is outside of the screen", "選取的區域不在螢幕上"))
    }

    /// The name of what is being captured.
    pub fn label(&self) -> String {
        self.workflow.as_ref().map_or_else(|| self.action.label().to_owned(), |w| w.name.clone())
    }
}

impl App {
    /// Whether something is about to be captured, or being chosen.
    pub(super) fn is_choosing(&self) -> bool {
        self.selection.is_some() || self.capturing || self.pending.is_some()
    }

    /// Makes the workflow, if it is one, that of the capture in progress and
    /// returns what to do.
    pub(super) fn adopt(&mut self, target: &ActiveEventLoop, trigger: Trigger) -> Option<Action> {
        match trigger {
            Trigger::Action(action) => {
                self.workflow = None;
                Some(action)
            }
            Trigger::Workflow(name) => {
                let Some(workflow) = self.shared.settings.workflow(&name).cloned() else {
                    let text = t("There is no workflow with this name:", "找不到這個工作流程：");
                    self.fail(target, format!("{text} {name}"));
                    return None;
                };
                let action = workflow.action;
                self.workflow = Some(Arc::new(workflow));
                Some(action)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn intervals_are_easy_to_read() {
        for (seconds, text) in [(1, "1 s"), (90, "1 min 30 s"), (3600, "1 h"), (86399, "23 h 59 min 59 s")] {
            assert_eq!(super::spoken(seconds), text);
        }
    }
}
