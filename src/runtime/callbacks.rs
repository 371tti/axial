//! Collect one opportunity per surface. The clock and placement rules in
//! schedule operate on times and output IDs without touching Wayland state.
use super::*;
use axial_config::ClientSync;
use schedule::{Clocks, Ticks};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Callbacks {
    history: HashMap<WlSurface, Notified>,
    captured: HashMap<WlSurface, bool>,
    // Only the capacity survives a dispatch. No queued surface outlives its batch.
    timed: Vec<schedule::Callback<Delivery>>,
}

impl Callbacks {
    pub fn forget(&mut self, surface: &WlSurface) {
        self.history.remove(surface);
        self.captured.remove(surface);
    }

    // Capture the matching sample before the commit is moved into Desktop,
    // but include the cost of applying it in the response time.
    pub fn response(&mut self, commit: &axial_wl::SurfaceCommit) -> Option<impl FnOnce() + '_> {
        let sent = commit.after_callback?;
        let state = self.history.get_mut(&commit.surface)?;
        let (_, end) = state.sample.take_if(|(start, _)| *start == sent)?;
        Some(move || {
            let ready = Instant::now();
            if ready <= end {
                state.response.observe(ready - sent);
            }
        })
    }

    pub fn grant_capture(&mut self, control: &WaylandControl, surfaces: &axial_wl::FrameSurfaces) {
        for (s, normal) in control.pending_callbacks(surfaces) {
            if !control.visible_on_output(s) {
                *self.captured.entry(s.clone()).or_default() |= normal;
            }
        }
    }
}

#[derive(Default)]
struct Notified {
    until: Option<Instant>,
    ticks: Ticks,
    copy: Option<ObjectId>,
    response: schedule::Estimate,
    sample: Option<(Instant, Instant)>,
    timer: Option<schedule::Timer>,
}

struct Delivery {
    surface: WlSurface,
    hovered: bool,
    ticks: Ticks,
    copy: Option<ObjectId>,
    selection: Option<(Instant, Duration)>,
}

#[derive(Default)]
struct Visible {
    normal: bool,
    request: Option<ObjectId>,
    clocks: Clocks,
    captured: bool,
    hovered: bool,
}

impl Visible {
    // Without a synchronized clock, each distinct capture request, image
    // update or pointer motion grants at most one opportunity.
    fn eligible(&self, updated: bool, last: &Notified) -> bool {
        updated
            || self.captured
            || self.hovered
            || (self.request.is_some() && self.request != last.copy)
    }
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn set_scheduling(
        &mut self,
        screens: &mut [Screen],
        next: Scheduling,
    ) -> Scheduling {
        if self.scheduling.outputs != next.outputs || self.scheduling.clients != next.clients {
            self.callbacks.history.clear();
            for (screen, config) in screens.iter_mut().zip(&next.outputs) {
                screen.clock.configure(config);
            }
        } else if self.scheduling != next {
            for state in self.callbacks.history.values_mut() {
                state.timer = None;
            }
        }
        std::mem::replace(&mut self.scheduling, next)
    }

    fn callback_requests(
        &mut self,
        screens: &[Screen],
        active_outputs: bool,
        now: Instant,
        margin: Duration,
    ) -> HashMap<WlSurface, Visible> {
        let mut pending = HashMap::<WlSurface, Visible>::new();
        for view in self.desktop.views.values() {
            let source = view.source();
            let Some(visible) = self.control.visible(source) else {
                continue;
            };
            let clock = if let Some(i) = source.physical() {
                if !active_outputs || !self.desktop.outputs[i].connected {
                    continue;
                }
                screens[i].clock.opportunity(now, margin).map(|mut q| {
                    q.priority = view.priority.unwrap_or(q.priority);
                    (i, q)
                })
            } else {
                None
            };
            let capture = self.control.copy_request(source);
            if source.physical().is_none() && capture.is_none() && !self.controls.pending(source) {
                continue;
            }
            for (surface, normal) in self.control.pending_callbacks(visible) {
                let entry = pending.entry(surface.clone()).or_default();
                entry.normal |= normal;
                if let Some(clock) = clock {
                    entry.clocks.push(clock);
                }
                if entry.request.is_none() {
                    entry.request.clone_from(&capture);
                }
            }
        }
        for (surface, &normal) in &self.callbacks.captured {
            let entry = pending.entry(surface.clone()).or_default();
            entry.normal |= normal;
            entry.captured = true;
        }
        // Between captures only a new motion can grant an extra opportunity.
        for input in &mut self.inputs {
            let Some((id, surface)) = input.hover.take() else {
                continue;
            };
            if let Some(view) = self.desktop.views.get(&id)
                && self.control.callback_pending(&surface)
            {
                // Hit testing uses the current camera. A virtual view can move
                // between copies, or receive input before its first copy.
                let preview = self
                    .control
                    .visible(view.source())
                    .is_some_and(|f| f.previews.contains(&surface));
                let entry = pending.entry(surface.clone()).or_default();
                entry.normal |= !preview;
                entry.hovered = true;
                input.hover = Some((id, surface));
            }
        }
        pending
    }

    fn client_policy(&self, surface: &WlSurface, ranked: bool) -> (Option<WindowId>, ClientSync) {
        let clients = &self.scheduling.clients;
        if !ranked && clients.is_empty() {
            return (None, ClientSync::default());
        }
        let window = self.desktop.owning_window(surface, &self.control);
        let policy = window
            .filter(|_| !clients.is_empty())
            .and_then(|id| self.desktop.windows()[&id].with_app_id(|app| clients.get(app)))
            .copied()
            .unwrap_or_default();
        (window, policy)
    }

    pub(super) fn dispatch_callbacks(
        &mut self,
        screens: &[Screen],
        now: Instant,
        active_outputs: bool,
        margin: Duration,
        jobs: &[schedule::Slot],
    ) -> Option<Instant> {
        if !self.control.has_grants() {
            return None;
        }
        let interval = self
            .desktop
            .thumbnail_fps
            .filter(|&fps| fps > 0)
            .map(|fps| Duration::from_secs_f64(1. / f64::from(fps)));
        let pending = self.callback_requests(screens, active_outputs, now, margin);
        let mut wake = None;
        let schedule = self.scheduling.mode != ClientScheduling::Immediate;
        let mut timed = std::mem::take(&mut self.callbacks.timed);
        let ranked = matches!(
            self.scheduling.mode,
            ClientScheduling::Spread | ClientScheduling::Hybrid
        );
        let focused = if ranked {
            (0..self.inputs.len())
                .filter_map(|i| {
                    let focus = self.control.keyboard_focus_for(i)?;
                    self.desktop.owning_window(&focus, &self.control)
                })
                .collect::<HashSet<_>>()
        } else {
            HashSet::new()
        };
        for (surface, visible) in pending {
            let Some((last_done, updated)) = self.control.ready_callback(&surface) else {
                continue;
            };
            let mut limit = if visible.normal {
                Duration::ZERO
            } else if let Some(limit) = interval {
                limit
            } else {
                continue;
            };
            let (window, policy) = self.client_policy(&surface, ranked);
            if policy.sync
                && let Some(us) = policy.sync_period_us
            {
                limit = limit.max(Duration::from_micros(us.get().into()));
            }
            let mut at = last_done.map_or(now, |last| last + limit);
            let last = self.callbacks.history.entry(surface.clone()).or_default();
            let (selection, ticks) = if policy.sync && !visible.clocks.is_empty() {
                if let Some(prev) = last.until {
                    at = at.max(prev);
                }
                let (q, ticks) = schedule::shared(
                    visible.clocks,
                    at.max(now) + Duration::from_nanos(1),
                    &last.ticks,
                );
                (Some(q), ticks)
            } else {
                if !visible.eligible(updated, last) {
                    continue;
                }
                (None, Ticks::new())
            };
            // A client updating this SHM image before the upload retires would
            // force a full copy into a new texture, even for a tiny damage rect.
            if policy.sync
                && updated
                && self
                    .desktop
                    .surfaces
                    .get(&surface)
                    .is_some_and(|s| self.renderer.uploading(&s.texture))
            {
                continue;
            }
            let delivery = Delivery {
                surface,
                hovered: visible.hovered,
                ticks,
                copy: visible.request,
                selection: selection.map(|q| (q.at, screens[q.output].clock.period())),
            };
            // Honour a timer even if this dispatch was late enough for the
            // clock to advance. Otherwise a busy loop can defer it forever.
            if schedule
                && let Some(target) = selection
                && let Some(lead) = last.response.prediction(margin)
                && last.timer.is_none_or(|timer| timer.at > now)
            {
                let priority = window.map_or(0, |id| {
                    self.desktop
                        .window_priorities
                        .get(&id)
                        .copied()
                        .unwrap_or_else(|| i32::from(focused.contains(&id)))
                });
                timed.push(schedule::Callback {
                    target,
                    priority,
                    lead,
                    at,
                    timer: last.timer,
                    payload: delivery,
                });
            } else {
                self.deliver(delivery, at, None, now, &mut wake);
            }
        }
        schedule::place(self.scheduling.mode, now, jobs, &mut timed);
        for callback in timed.drain(..) {
            let timer = callback.planned();
            self.deliver(callback.payload, callback.at, Some(timer), now, &mut wake);
        }
        self.callbacks.timed = timed;
        self.callbacks
            .captured
            .retain(|s, _| self.control.callback_pending(s));
        wake
    }

    fn deliver(
        &mut self,
        delivery: Delivery,
        at: Instant,
        timer: Option<schedule::Timer>,
        now: Instant,
        wake: &mut Option<Instant>,
    ) {
        let last =
            self.callbacks.history.get_mut(&delivery.surface).expect(
                "Callback delivery requires the notification state created during scheduling",
            );
        if at > now {
            last.timer = timer;
            *wake = Some(wake.map_or(at, |prev| prev.min(at)));
            return;
        }
        let Delivery {
            surface,
            hovered,
            ticks,
            copy,
            selection,
        } = delivery;
        let sent = self.control.finish_idle_callbacks(&surface);
        last.timer = None;
        last.until = selection.map(|(q, _)| q);
        last.sample = sent
            .zip(selection)
            .map(|(sent, (q, period))| (sent, q + period));
        last.ticks = ticks;
        last.copy = copy;
        if hovered {
            for input in &mut self.inputs {
                if input.hover.as_ref().is_some_and(|(_, hit)| hit == &surface) {
                    input.hover = None;
                }
            }
        }
    }
}
