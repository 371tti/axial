use crate::{Layout, draw::DrawList};
use std::collections::{HashMap, HashSet};

use super::*;

#[derive(Default)]
pub(super) struct Notified {
    until: Option<Instant>,
    ticks: Ticks,
    copy: Option<ObjectId>,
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
) -> (Instant, Ticks) {
    let priority = clocks
        .iter()
        .map(|(_, c)| c.priority)
        .max()
        .expect("synchronized output");
    clocks.retain(|(_, c)| c.priority == priority);
    for (id, c) in &mut clocks {
        let last = previous.iter().find(|(i, _)| i == id).map(|&(_, t)| t);
        c.advance_to(after, last);
    }
    let &(_, fast) = clocks
        .iter()
        .min_by_key(|(id, c)| (c.period, c.nominal, *id))
        .expect("highest priority");
    let mut q = fast.at;
    let mut ticks = Ticks::new();
    for &(id, c) in &clocks {
        if c.nominal >= fast.nominal - fast.period / 2 && c.nominal < fast.nominal + fast.period / 2
        {
            q = q.min(c.at);
            ticks.push((id, c.nominal));
        }
    }
    (q, ticks)
}

// Valid for one dispatch batch at one animation timestamp. Never cache across
// input or client dispatches. Occlusion for idle inhibition still needs its own test.
pub(super) struct Prepared {
    pub layout: Layout,
    pub layout_time: Option<Duration>,
    pub draw: Option<(DrawList, Option<Duration>)>,
}

pub(super) type Plans = HashMap<usize, Prepared>;

impl<W: WindowManager> Runtime<W> {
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
            let changed: HashSet<_> = self
                .desktop
                .changed
                .iter()
                .filter(|s| s.is_alive())
                .cloned()
                .map(axial_wl::root_surface)
                .collect();
            for (&id, top) in &self.desktop.windows {
                let root = top.wl_surface();
                let update = all_windows || changed.contains(root);
                if update && let Some(g) = self.desktop.geometry(root) {
                    self.control.update_window_source(root, id.get(), g.size());
                }
                let source = CaptureSource::Window(id.get());
                if (update || damage.contains(Damage::CURSOR))
                    && self.control.capture_in_use(source)
                {
                    self.control.damage_captures(source, !update);
                }
            }
        }
        let mut affected = Vec::new();
        for (&id, view) in &self.desktop.views {
            let source = self.desktop.capture_source(id);
            let output = source.physical();
            if output.is_none()
                && !self.control.capture_in_use(source)
                && !self.controls.pending(id)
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
                    let start = self.renderer.timing().map(|_| Instant::now());
                    let cursor = output.is_some()
                        || self.controls.pending(id)
                        || self.control.captures_cursors(source);
                    let list = self.draw_viewport(&plan.layout, id, cursor, now)?;
                    let overlay = view.stats.is_some() && self.stats_csv.is_none();
                    let unchanged =
                        !list.next_frame && !list.cursor_animation && matches(&list, overlay);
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
                screens[i].clock.opportunity(now, margin).map(|q| (i, q))
            } else {
                None
            };
            let capture = self.control.copy_request(source);
            if source.physical().is_none() && capture.is_none() && !self.controls.pending(id) {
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
            let policy = if self.client_sync.is_empty() {
                axial_config::ClientSync::default()
            } else {
                self.desktop
                    .id(&axial_wl::root_surface(surface.clone()))
                    .and_then(|id| self.desktop.windows.get(&id))
                    .and_then(|top| self.client_sync.get(&top.metadata().1))
                    .copied()
                    .unwrap_or_default()
            };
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
            if at > now {
                wake = Some(wake.map_or(at, |prev: Instant| prev.min(at)));
                continue;
            }
            self.control.finish_idle_callbacks(&surface);
            last.until = selection;
            last.ticks = ticks;
            last.copy = visible.capture;
            for input in self
                .inputs
                .iter_mut()
                .filter(|i| i.hover.as_ref().is_some_and(|(_, hit)| hit == &surface))
            {
                input.hover = None;
            }
        }
        self.captured
            .retain(|s, _| self.control.callback_pending(s));
        wake
    }
}

/// Only the selected scanout frame has a submission deadline. Standalone
/// captures run in gaps, including on a screen awaiting a page flip.
#[derive(Clone, Copy)]
pub(super) enum Next {
    Wait(Option<Instant>),
    Window(u64),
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
    last_window: bool,
    jobs: Vec<schedule::Slot>,
    pub capture: schedule::Estimate,
}

impl Schedule {
    pub(super) fn next<W: WindowManager>(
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
                if !output.connected
                    || !(screen.dirty
                        || rt.controls.pending(output.viewport)
                        || rt.control.scanout_pending(i))
                {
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
                if !screen.retry.ready(now) {
                    let at = screen.retry.after.expect("retry deadline");
                    wake = Some(wake.map_or(at, |other: Instant| other.min(at)));
                    continue;
                }
                self.jobs.push(screen.clock.request(i, now, margin));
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
                self.last_window = matches!(work, Next::Window(_));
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
            kms.available_target(i).expect("selected a free target")
        });
        self.next_screen = (i + 1) % screens.len();
        self.last_offscreen = false;
        Next::View {
            viewport: rt.desktop.outputs[i].viewport,
            target: Some(screens[i].targets[target]),
        }
    }

    fn capture_work<W: WindowManager>(
        &self,
        rt: &Runtime<W>,
        screens: &[Screen],
        active: bool,
    ) -> Option<Next> {
        let window = rt.control.pending_window(screens[0].can_read());
        let views = &rt.desktop.views;
        if (self.last_window || window.is_none())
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
                    rt.control.offscreen_pending(source, can_read)
                        || can_read && source.physical().is_none() && rt.controls.pending(id)
                })
        {
            return Some(Next::View {
                viewport,
                target: None,
            });
        }
        window.map(Next::Window)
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
        assert_eq!(q, at(14667));
        assert_eq!(ticks.as_slice(), &[(1, at(16667))]);
        slow.priority = 0;
        let (q, ticks) = shared(clocks(fast, slow), start, &Ticks::new());
        assert_eq!(q, at(14667));
        assert_eq!(ticks.len(), 2);
        // A plan moved later after a grant. Neither output can send it twice.
        slow.at = at(15000);
        let (next, _) = shared(clocks(fast, slow), q, &ticks);
        assert_eq!(next, at(22240));
    }
}
