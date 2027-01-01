use crate::{Layout, draw::DrawList};
use std::collections::{HashMap, HashSet};

use super::*;
use schedule::Selection;

#[derive(Default)]
pub(super) struct Notified {
    until: Option<Instant>,
    ticks: Ticks,
    copy: Option<ObjectId>,
    response: schedule::Estimate,
    sample: Option<(Instant, Instant)>,
    pub timer: Option<schedule::Timer>,
}

impl Notified {
    // At most one response per callback, even if a client submits multiple
    // buffers. The time includes the acquire fence and applying the image.
    pub fn observe(&mut self, sent: Instant) {
        if let Some((_, end)) = self.sample.take_if(|(start, _)| *start == sent) {
            let ready = Instant::now();
            // An attachment after a full missed period may just follow a pause.
            if ready <= end {
                self.response.observe(ready - sent);
            }
        }
    }
}

struct Delivery {
    surface: WlSurface,
    ticks: Ticks,
    copy: Option<ObjectId>,
    selection: Option<(Instant, Duration)>,
}

#[derive(Default)]
struct Visible {
    normal: bool,
    capture: Option<ObjectId>,
    clocks: smallvec::SmallVec<[(usize, schedule::Opportunity); 2]>,
}

type Ticks = smallvec::SmallVec<[(usize, Instant); 2]>;

// Group by the nominal cadence. Adjusting a frame's preparation time cannot
// grant a second callback for a tick that was already included in a group.
fn shared(
    mut clocks: smallvec::SmallVec<[(usize, schedule::Opportunity); 2]>,
    after: Instant,
    previous: &Ticks,
) -> (Selection, Ticks) {
    let priority = clocks
        .iter()
        .map(|(_, c)| c.priority)
        .max()
        .expect("Shared frame callback selection requires at least one synchronized output");
    clocks.retain(|(_, c)| c.priority == priority);
    for (id, c) in &mut clocks {
        let last = previous.iter().find(|(i, _)| i == id).map(|&(_, t)| t);
        c.advance_to(after, last);
    }
    let &(owner, fast) = clocks
        .iter()
        .min_by_key(|(id, c)| (c.period, c.nominal, *id))
        .expect("Priority filtering must retain at least one frame callback owner");
    let mut target = Selection {
        at: fast.at,
        output: owner,
        tick: fast.nominal,
    };
    let mut ticks = Ticks::new();
    for &(id, c) in &clocks {
        if c.nominal >= fast.nominal - fast.period / 2 && c.nominal < fast.nominal + fast.period / 2
        {
            if c.at < target.at {
                target = Selection {
                    at: c.at,
                    output: id,
                    tick: c.nominal,
                };
            }
            ticks.push((id, c.nominal));
        }
    }
    (target, ticks)
}

// Valid for one dispatch batch at one animation timestamp. Never cache across
// input or client dispatches. Occlusion for idle inhibition still needs its own test.
pub(super) struct Prepared {
    pub layout: Layout,
    pub layout_time: Option<Duration>,
    draw: Option<(DrawList, Option<Duration>)>,
}

impl Prepared {
    pub fn inspect(&self, csv: &mut Trace, viewport: usize) -> Result<()> {
        let list = self.draw.as_ref().and_then(|(_, time)| *time);
        if self.layout_time.is_some() || list.is_some() {
            csv.inspect(viewport, self.layout_time, list)?;
        }
        Ok(())
    }

    // A pointer refresh can dispatch Wayland work between demand and submission.
    // Only reuse a clean list with the exact cursor policy of the selected copy.
    pub fn take_list<W: WindowManager<crate::Snapshot>>(
        &mut self,
        rt: &Runtime<W>,
        id: usize,
        cursor: bool,
        lock: Option<usize>,
        now: Instant,
    ) -> Result<(DrawList, Option<Duration>)> {
        if lock.is_none()
            && rt.desktop.dirty.is_empty()
            && let Some(cached) = self
                .draw
                .take_if(|(list, _)| list.cursor_start.is_some() == cursor)
        {
            return Ok(cached);
        }
        let start = rt.renderer.timing().map(|_| Instant::now());
        let list = match lock {
            Some(i) => rt.draw_lock(i),
            None => rt.draw_viewport(&self.layout, id, cursor, now)?,
        };
        Ok((list, start.map(|s| s.elapsed())))
    }
}

pub(super) type Plans = HashMap<usize, Prepared>;

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn scanout_pending(&self, output: usize) -> bool {
        let source = CaptureSource::Physical(output);
        self.control
            .capture_pending(source, CapturePass::Display, self.controls.pending(source))
    }

    pub(super) fn prepare(&self, id: usize, now: Instant) -> Prepared {
        let start = self.renderer.timing().map(|_| Instant::now());
        let layout = self.render_layout(id, now);
        Prepared {
            layout,
            layout_time: start.map(|s| s.elapsed()),
            draw: None,
        }
    }

    // Inspection never advances the composition. Coalescing must not erase
    // a move, unmap or cursor crossing before drawing.
    pub(super) fn damage_views(
        &mut self,
        screens: &mut [Screen],
        now: Instant,
        plans: &mut Plans,
    ) -> Result<()> {
        let mut damage = std::mem::take(&mut self.desktop.dirty);
        if damage.is_empty() {
            return Ok(());
        }
        if damage.intersects(Damage::WM | Damage::OUTPUT) {
            self.sync_decorations(now);
        }
        if damage.intersects(Damage::CURSOR | Damage::OUTPUT) {
            self.update_cursor_motions(now);
        }
        let all_windows = damage.intersects(Damage::OUTPUT | Damage::TREE);
        if damage.contains(Damage::TREE) {
            damage = (damage - Damage::TREE) | Damage::SURFACE | Damage::INPUT;
        }
        if self.control.window_capture_enabled() {
            let mut update = |id: WindowId, root: &WlSurface| {
                if let Some(g) = self.desktop.geometry(root) {
                    self.control.update_window_source(root, id.get(), g.size());
                }
                self.control
                    .damage_captures(CaptureSource::Window(id.get()), false);
            };
            if all_windows {
                for (&id, top) in self.desktop.windows() {
                    update(id, top.wl_surface());
                }
            } else {
                let mut updated = HashSet::new();
                for surface in self.desktop.changed.iter().filter(|s| s.is_alive()) {
                    let root = axial_wl::root_surface(surface.clone());
                    if let Some(id) = self.desktop.id(&root)
                        && updated.insert(id)
                    {
                        update(id, &root);
                    }
                }
                if damage.contains(Damage::CURSOR) {
                    self.control.damage_window_cursors();
                }
            }
        }
        let mut affected = Vec::new();
        for (&id, view) in &self.desktop.views {
            let source = self.desktop.capture_source(id);
            let output = source.physical();
            if output.is_none()
                && !self.control.capture_in_use(source)
                && !self.controls.pending(source)
            {
                continue;
            }
            let previous = self.control.visible(source);
            let changed = damage.contains(Damage::OUTPUT)
                || previous.is_none_or(|s| s.affected(&self.desktop.changed));
            let matches = |list: &DrawList, overlay| {
                previous == Some(&list.surfaces)
                    && view
                        .scene
                        .composition
                        .matches(&list.items, list.cursor_start, overlay)
            };
            if self.control.locked()
                && let Some(i) = output
            {
                screens[i].dirty |= changed || !matches(&self.draw_lock(i), false);
                continue;
            }
            if !changed && !output.is_some_and(|i| screens[i].dirty) {
                let plan = plans.entry(id).or_insert_with(|| self.prepare(id, now));
                if !plan.layout.next_frame {
                    // Inspection time includes choosing cursors and comparing the scene.
                    let start = self.renderer.timing().map(|_| Instant::now());
                    let cursor = output.is_some()
                        || self.controls.pending(source)
                        || self.control.captures_cursors(source);
                    let list = self.draw_viewport(&plan.layout, id, cursor, now)?;
                    let unchanged = !list.animated() && matches(&list, self.stats_overlay);
                    plan.draw = Some((list, start.map(|s| s.elapsed())));
                    if unchanged {
                        continue;
                    }
                }
            }
            affected.push(id);
            self.control
                .damage_captures(source, damage == Damage::CURSOR);
            if let Some(i) = output {
                screens[i].dirty = true;
            }
        }
        self.desktop.changed.clear();
        for id in affected {
            self.desktop.viewport_mut(id).reasons |= damage;
        }
        Ok(())
    }

    pub(super) fn idle_inhibited(&self, now: Instant, plans: &Plans) -> Result<bool> {
        if !self.control.check_inhibitors() {
            return Ok(false);
        }
        for &id in self.desktop.views.keys() {
            let visible = match self.desktop.output_for(id) {
                Some(index) => self.desktop.outputs[index].connected,
                None => self.control.capture_in_use(CaptureSource::Virtual(id)),
            };
            if visible {
                let fresh;
                let layout =
                    if let Some(plan) = plans.get(&id).filter(|_| self.desktop.dirty.is_empty()) {
                        &plan.layout
                    } else {
                        fresh = self.render_layout(id, now);
                        &fresh
                    };
                if self
                    .desktop
                    .inhibitor_visible(layout, id, |s| self.control.inhibits_idle(s))?
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(super) fn grant_capture(&mut self, surfaces: &axial_wl::FrameSurfaces) {
        for (s, normal) in self.control.pending_callbacks(surfaces) {
            if !self.control.visible_on_output(s) {
                *self.captured.entry(s.clone()).or_default() |= normal;
            }
        }
    }

    pub(super) fn callbacks(
        &mut self,
        screens: &[Screen],
        now: Instant,
        interval: Option<Duration>,
        active_outputs: bool,
        margin: Duration,
        jobs: &[schedule::Slot],
    ) -> Option<Instant> {
        let mut wake = None;
        if !self.control.has_grants() {
            return None;
        }
        let mut pending = HashMap::<WlSurface, Visible>::new();
        for &id in self.desktop.views.keys() {
            let source = self.desktop.capture_source(id);
            let Some(visible) = self.control.visible(source) else {
                continue;
            };
            let clock = if let Some(i) = source.physical() {
                if !active_outputs || !self.desktop.outputs[i].connected {
                    continue;
                }
                screens[i].clock.opportunity(now, margin).map(|mut q| {
                    q.priority = self.desktop.views[&id].priority.unwrap_or(q.priority);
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
                if entry.capture.is_none() {
                    entry.capture.clone_from(&capture);
                }
            }
        }
        for (surface, &normal) in &self.captured {
            pending.entry(surface.clone()).or_default().normal |= normal;
        }
        // Between captures only a new motion can grant an extra opportunity.
        for input in &mut self.inputs {
            let Some((id, surface)) = input.hover.take() else {
                continue;
            };
            if self.desktop.views.contains_key(&id) && self.control.callback_pending(&surface) {
                // Hit testing uses the current camera. A virtual view can move
                // between copies, or receive input before its first copy.
                let preview = self
                    .control
                    .visible(self.desktop.capture_source(id))
                    .is_some_and(|f| f.previews.contains(&surface));
                pending.entry(surface.clone()).or_default().normal |= !preview;
                input.hover = Some((id, surface));
            }
        }
        let schedule = self.scheduling.mode != ClientScheduling::Immediate;
        let mut timed = Vec::new();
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
            let window = if ranked || !self.scheduling.clients.is_empty() {
                self.desktop.owning_window(&surface, &self.control)
            } else {
                None
            };
            let policy = window
                .filter(|_| !self.scheduling.clients.is_empty())
                .and_then(|id| {
                    self.desktop.windows()[&id].with_app_id(|id| self.scheduling.clients.get(id))
                })
                .copied()
                .unwrap_or_default();
            if policy.sync
                && let Some(us) = policy.sync_period_us
            {
                limit = limit.max(Duration::from_micros(us.get().into()));
            }
            let mut at = last_done.map_or(now, |last| last + limit);
            let last = self.notified.entry(surface.clone()).or_default();
            let (selection, ticks) = if policy.sync && !visible.clocks.is_empty() {
                if let Some(prev) = last.until {
                    at = at.max(prev);
                }
                let (q, ticks) = shared(
                    visible.clocks,
                    at.max(now) + Duration::from_nanos(1),
                    &last.ticks,
                );
                (Some(q), ticks)
            } else {
                (None, Ticks::new())
            };
            if selection.is_none() {
                let grant = visible.capture.is_some() && visible.capture != last.copy;
                if !grant
                    && !self.captured.contains_key(&surface)
                    && !updated
                    && !self
                        .inputs
                        .iter()
                        .any(|i| i.hover.as_ref().is_some_and(|(_, hit)| hit == &surface))
                {
                    continue;
                }
            }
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
                ticks,
                copy: visible.capture,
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
        for callback in timed {
            let timer = callback.planned();
            self.deliver(callback.payload, callback.at, Some(timer), now, &mut wake);
        }
        self.captured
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
        let last = self
            .notified
            .get_mut(&delivery.surface)
            .expect("Callback delivery requires the notification state created during scheduling");
        if at > now {
            last.timer = timer;
            *wake = Some(wake.map_or(at, |prev| prev.min(at)));
            return;
        }
        let Delivery {
            surface,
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
        for input in &mut self.inputs {
            if input.hover.as_ref().is_some_and(|(_, hit)| hit == &surface) {
                input.hover = None;
            }
        }
    }
}

/// Only the selected scanout frame has a submission deadline. Standalone
/// captures run in gaps, including on a screen awaiting a page flip.
#[derive(Clone, Copy)]
pub(super) enum Next {
    Wait(Option<Instant>),
    Capture(CaptureSource),
    View {
        viewport: usize,
        target: Option<RenderTargetId>,
    },
}

#[derive(Default)]
pub(super) struct Schedule {
    next_screen: usize,
    last_view: usize,
    last_offscreen: bool,
    capture_due: Option<Instant>,
    last_capture: bool,
    pub jobs: Vec<schedule::Slot>,
    pub capture: schedule::Estimate,
}

impl Schedule {
    pub(super) fn next<W: WindowManager<crate::Snapshot>>(
        &mut self,
        rt: &Runtime<W>,
        screens: &mut [Screen],
        kms: Option<&KmsOutput>,
        active: bool,
        now: Instant,
        margin: Duration,
    ) -> Next {
        let active = active && rt.pending_vt.is_none();
        let mut wake = None;
        self.jobs.clear();
        if active {
            for i in (self.next_screen..screens.len()).chain(0..self.next_screen) {
                let screen = &mut screens[i];
                let output = &rt.desktop.outputs[i];
                screen.clock.planned(None);
                if !output.connected || !(screen.dirty || rt.scanout_pending(i)) {
                    screen.clock.skip();
                    continue;
                }
                // Until the flip arrives a continuing output can protect a
                // future slot, but can never trigger immediate work.
                if screen.flip.is_some() {
                    if screen
                        .clock
                        .opportunity(now, margin)
                        .is_none_or(|q| q.at <= now)
                    {
                        continue;
                    }
                } else if kms.is_some_and(|kms| kms.available_target(i).is_none()) {
                    continue;
                }
                if let Some(at) = screen.retry.after.filter(|&at| at > now) {
                    wake = Some(wake.map_or(at, |other: Instant| other.min(at)));
                    continue;
                }
                let mut slot = screen.clock.request(i, now, margin);
                if slot.priority.is_some()
                    && let Some(priority) = rt.desktop.views[&output.viewport].priority
                {
                    slot.priority = Some(priority);
                }
                self.jobs.push(slot);
            }
        }
        schedule::plan(now, &mut self.jobs);
        for slot in &self.jobs {
            screens[slot.index].clock.planned(Some(slot.start()));
        }
        // A future flip can reserve its slot, but only a free output can wake us.
        let first = self
            .jobs
            .iter()
            .copied()
            .find(|s| screens[s.index].flip.is_none());
        if let Some(work) = self.capture_work(rt, screens, active) {
            let reserved = self.jobs.iter().find(|s| s.priority.is_some());
            // A slow capture may never fit, especially after an outlier. Give
            // the output one period to make room, then service the request.
            let can_start = reserved.is_none_or(|s| {
                now + self.capture.budget(1900, margin) <= s.start()
                    || now
                        >= *self
                            .capture_due
                            .get_or_insert_with(|| now + screens[s.index].clock.period())
            });
            if can_start && (!self.last_offscreen || first.is_none_or(|s| s.start() > now)) {
                self.capture_due = None;
                self.last_offscreen = true;
                self.last_capture = matches!(work, Next::Capture(_));
                if let Next::View { viewport, .. } = work {
                    self.last_view = viewport;
                }
                return work;
            }
        } else {
            self.capture_due = None;
        }
        let Some(slot) = first else {
            return Next::Wait(wake);
        };
        if slot.start() > now {
            return Next::Wait(Some(wake.map_or(slot.start(), |at| at.min(slot.start()))));
        }
        let i = slot.index;
        let target = kms.map_or(0, |kms| {
            kms.available_target(i).unwrap_or_else(|| {
                panic!("Scheduled KMS output {i} no longer has a free scanout target")
            })
        });
        self.next_screen = (i + 1) % screens.len();
        self.last_offscreen = false;
        Next::View {
            viewport: rt.desktop.outputs[i].viewport,
            target: Some(screens[i].targets[target]),
        }
    }

    fn capture_work<W: WindowManager<crate::Snapshot>>(
        &self,
        rt: &Runtime<W>,
        screens: &[Screen],
        active: bool,
    ) -> Option<Next> {
        let capture = rt.control.pending_capture(screens[0].can_read());
        let views = &rt.desktop.views;
        if (self.last_capture || capture.is_none())
            && let Some((&viewport, _)) = views
                .range(self.last_view + 1..)
                .chain(views.range(..=self.last_view))
                .find(|&(&id, _)| {
                    let source = rt.desktop.capture_source(id);
                    // A DMA-BUF destination bypasses the CPU readback slot,
                    // but never the physical session and connector checks.
                    if source
                        .physical()
                        .is_some_and(|i| !active || !rt.desktop.outputs[i].connected)
                    {
                        return false;
                    }
                    let can_read = screens[source.output()].can_read();
                    rt.control.capture_pending(
                        source,
                        CapturePass::Offscreen { can_read },
                        rt.controls.pending(source),
                    )
                })
        {
            return Some(Next::View {
                viewport,
                target: None,
            });
        }
        capture.map(Next::Capture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_surface_uses_one_tick_and_ignores_lower_priority_views() {
        let start = Instant::now();
        let at = |us| start + Duration::from_micros(us);
        let output = |nominal, q, period, priority| schedule::Opportunity {
            nominal: at(nominal),
            at: at(q),
            period: Duration::from_micros(period),
            priority,
            grid: None,
        };
        let fast = output(18180, 16180, 6060, 0);
        let mut slow = output(16667, 14667, 16667, 1);
        let clocks = |a, b| smallvec::smallvec![(0, a), (1, b)];
        let (q, ticks) = shared(clocks(fast, slow), start, &Ticks::new());
        assert_eq!(
            q,
            Selection {
                at: at(14667),
                output: 1,
                tick: at(16667)
            }
        );
        assert_eq!(ticks.as_slice(), &[(1, at(16667))]);
        slow.priority = 0;
        let (q, ticks) = shared(clocks(fast, slow), start, &Ticks::new());
        assert_eq!(
            q,
            Selection {
                at: at(14667),
                output: 1,
                tick: at(16667)
            }
        );
        assert_eq!(ticks.len(), 2);
        // A plan moved later after a grant. Neither output can send it twice.
        slow.at = at(15000);
        let (next, _) = shared(clocks(fast, slow), q.at, &ticks);
        assert_eq!(next.at, at(22240));
    }
}
