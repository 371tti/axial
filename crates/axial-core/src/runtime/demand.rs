use crate::{Layout, draw::DrawList};
use std::collections::{HashMap, HashSet};
use std::ops::Bound::{Excluded, Unbounded};

use super::*;

#[derive(Default)]
pub(super) struct Callbacks {
    pub physical: HashSet<WlSurface>,
    pub due: HashSet<WlSurface>,
    pub wake: Option<Instant>,
}

impl Callbacks {
    // Only a pending callback can arm a wakeup. Stop after one notification.
    fn idle_pending(&mut self, surface: &WlSurface, now: Instant, period: Duration) -> bool {
        let Some(at) = WaylandControl::callback_deadline(surface, now, period) else {
            return false;
        };
        if at <= now {
            WaylandControl::finish_idle_callbacks(surface, now);
            return false;
        }
        self.wake = Some(self.wake.map_or(at, |prev| prev.min(at)));
        true
    }
}

// Valid for one dispatch batch at one animation timestamp. Never cache across
// input or client dispatches. Occlusion for idle inhibition still needs its own test.
pub(super) struct Prepared {
    pub layout: Layout,
    pub layout_time: Option<Duration>,
    pub draw: Option<(DrawList, Option<Duration>)>,
}

pub(super) type Plans = HashMap<usize, Prepared>;

#[derive(Clone, Copy)]
pub(super) enum Work {
    Window(u64),
    View {
        viewport: usize,
        scanout: Option<RenderTargetId>,
    },
}

impl<W: WindowManager> Runtime<W> {
    // Alternate window and viewport captures independently of intervening scanouts.
    pub(super) fn next_capture(
        &self,
        screens: &[Screen],
        active: bool,
        last_view: usize,
        last_window: bool,
    ) -> Option<Work> {
        // A primary readback owns its capture recipients until the page flip.
        let window = self
            .control
            .pending_window(screens[0].can_read())
            .map(Work::Window);
        if !last_window && window.is_some() {
            return window;
        }
        let views = &self.desktop.views;
        views
            .range((Excluded(last_view), Unbounded))
            .chain(views.range(..=last_view))
            .map(|(&id, _)| id)
            .find(|&id| {
                let source = self.desktop.capture_source(id);
                let can_read =
                    screens[source.output()].can_read() && (source.physical().is_none() || active);
                self.control.offscreen_pending(source, can_read)
                    || can_read && source.physical().is_none() && self.controls.pending(id)
            })
            .map(|viewport| Work::View {
                viewport,
                scanout: None,
            })
            .or(window)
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
        let damage = std::mem::take(&mut self.desktop.dirty);
        if damage.is_empty() {
            return Ok(());
        }
        if damage.intersects(Damage::WM | Damage::OUTPUT) {
            self.sync_decorations(now);
        }
        if damage.intersects(Damage::CURSOR | Damage::OUTPUT) {
            self.update_cursor_motions(now);
        }
        if self.control.window_capture_enabled() {
            let changed: HashSet<_> = self
                .desktop
                .changed
                .iter()
                .filter(|s| s.is_alive())
                .map(|s| {
                    let mut node = s.clone();
                    while let Some(parent) = smithay::wayland::compositor::get_parent(&node) {
                        node = parent;
                    }
                    node
                })
                .collect();
            for (&id, top) in &self.desktop.windows {
                let root = top.wl_surface();
                let update = damage.contains(Damage::OUTPUT)
                    || changed.contains(root)
                    || (damage.contains(Damage::SURFACE) && changed.is_empty());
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
            let output = self.desktop.output_for(id);
            let source = output.map_or(CaptureSource::Virtual(id), CaptureSource::Physical);
            if output.is_none()
                && !self.control.capture_in_use(source)
                && !self.controls.pending(id)
            {
                continue;
            }
            if self.control.locked()
                && let Some(i) = output
            {
                let list = self.desktop.draw_lock(i, self.control.lock_surface(i));
                if damage.contains(Damage::OUTPUT)
                    || view.scene.affected(&self.desktop.changed)
                    || !view.scene.matches(&list, false)
                {
                    screens[i].dirty = true;
                }
                continue;
            }
            if !damage.contains(Damage::OUTPUT)
                && !view.scene.affected(&self.desktop.changed)
                && !output.is_some_and(|i| screens[i].dirty)
            {
                let plan = plans.entry(id).or_insert_with(|| self.prepare(id, now));
                if !plan.layout.next_frame {
                    let start = self.renderer.timing().map(|_| Instant::now());
                    let cursor = output.is_some()
                        || self.controls.pending(id)
                        || self.control.captures_cursors(source);
                    let list = self.draw_viewport(&plan.layout, id, cursor, now)?;
                    let overlay = view.stats.is_some() && self.stats_csv.is_none();
                    let unchanged = !list.next_frame
                        && !list.cursor_animation
                        && view.scene.matches(&list, overlay);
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

    pub(super) fn callbacks(
        &mut self,
        screens: &[Screen],
        now: Instant,
        interval: Option<Duration>,
        active_outputs: bool,
    ) -> Callbacks {
        let mut schedule = Callbacks::default();
        // One clock per visible surface. Physical outputs own notification when
        // mirrored. Any normal view lifts thumbnail throttling.
        struct Clock {
            period: Duration,
            normal: bool,
            busy: bool,
        }
        let refresh = |hz: u32| Duration::from_nanos(1_000_000_000_000 / u64::from(hz));
        let mut clocks = HashMap::new();
        for (&id, view) in &self.desktop.views {
            let output = self.desktop.output_for(id);
            let (hz, busy) = if let Some(i) = output {
                if !active_outputs || !self.desktop.outputs[i].connected {
                    continue;
                }
                let screen = &screens[i];
                let rendering = self
                    .renderer
                    .in_flight()
                    .is_some_and(|t| screen.targets.contains(&t));
                (
                    screen.mode.refresh_millihz,
                    screen.dirty || rendering || screen.flip.is_some(),
                )
            } else {
                let source = CaptureSource::Virtual(id);
                let pending = self.controls.pending(id);
                if !pending && !self.control.waiting_for_copy(source) {
                    continue;
                }
                (
                    screens[0].mode.refresh_millihz,
                    pending
                        || self.control.offscreen_pending(source, true)
                        || self.renderer.in_flight().is_some_and(|target| {
                            self.offscreens
                                .get(&source)
                                .is_some_and(|t| t.target == target)
                        }),
                )
            };
            let period = refresh(hz);
            for (surface, normal) in view.scene.surfaces.iter() {
                let clock = clocks.entry(surface).or_insert(Clock {
                    period,
                    normal,
                    busy,
                });
                clock.normal |= normal;
                if output.is_some() && schedule.physical.insert(surface.clone()) {
                    clock.period = period;
                    clock.busy = busy;
                } else if output.is_some() || !schedule.physical.contains(surface) {
                    clock.period = clock.period.min(period);
                    clock.busy |= busy;
                }
            }
        }
        // Between captures a toolkit may hold further motion until its next
        // frame callback. Grant only the hit surface one idle callback.
        for input in &mut self.inputs {
            let Some((id, surface)) = input.hover.take() else {
                continue;
            };
            if clocks.contains_key(&surface) {
                continue;
            }
            let Some(view) = self.desktop.views.get(&id) else {
                continue;
            };
            let mut period = refresh(screens[0].mode.refresh_millihz);
            if view.scene.surfaces.previews.contains(&surface) {
                let Some(limit) = interval else { continue };
                period = period.max(limit);
            }
            if schedule.idle_pending(&surface, now, period) {
                input.hover = Some((id, surface));
            }
        }
        for (surface, clock) in clocks {
            let limit = if clock.normal {
                Duration::ZERO
            } else if let Some(limit) = interval {
                limit
            } else {
                continue;
            };
            // Busy outputs collect the callbacks into their real submission.
            // An idle callback only opens the next opportunity to draw.
            if clock.busy {
                if WaylandControl::callback_deadline(surface, now, limit)
                    .is_some_and(|at| at <= now)
                {
                    schedule.due.insert(surface.clone());
                }
            } else {
                schedule.idle_pending(surface, now, limit.max(clock.period));
            }
        }
        schedule
    }
}
