use crate::{Layout, draw::DrawList};
use std::collections::{HashMap, HashSet};

use super::*;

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
            let source = view.source();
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
        for (&id, view) in &self.desktop.views {
            let visible = match view.source().physical() {
                Some(index) => self.desktop.outputs[index].connected,
                None => self.control.capture_in_use(view.source()),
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
                .find(|(_, view)| {
                    let source = view.source();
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
