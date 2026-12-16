use std::collections::HashSet;

use super::*;

#[derive(Default)]
pub(super) struct Callbacks {
    pub physical: HashSet<WlSurface>,
    pub due: HashSet<WlSurface>,
    pub wake: Option<Instant>,
}

impl<W: WindowManager> Runtime<W> {
    // Each viewport remembers the last submitted scene, not the last inspected one.
    // Thus coalescing cannot erase a move, unmap or cursor crossing before submission.
    pub(super) fn damage_views(&mut self, screens: &mut [Screen], now: Instant) -> Result<()> {
        let damage = std::mem::take(&mut self.desktop.dirty);
        if damage.is_empty() {
            return Ok(());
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
                    self.control.damage_captures(Some(source));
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
            if self.control.locked() {
                if let Some(i) = output {
                    let list = self.desktop.draw_lock(i, self.control.lock_surface(i));
                    if damage.contains(Damage::OUTPUT)
                        || view.scene.affected(&self.desktop.changed)
                        || !view.scene.matches(&list)
                    {
                        screens[i].dirty = true;
                    }
                }
                continue;
            }
            if !damage.contains(Damage::OUTPUT)
                && !view.scene.affected(&self.desktop.changed)
                && !output.is_some_and(|i| screens[i].dirty)
            {
                let layout = self
                    .wm
                    .layout(&self.desktop.view_for(&self.control, id), now);
                if !layout.next_frame {
                    let cursors = self
                        .cursors(id, layout.camera)
                        .filter(|_| !view.scene.cursorless);
                    let list = self
                        .desktop
                        .draw_viewport(&layout, id, cursors, |n| self.wm.camera(n))?;
                    if view.scene.matches(&list) {
                        continue;
                    }
                }
            }
            affected.push(id);
            self.control.damage_captures(Some(source));
            if let Some(i) = output {
                screens[i].dirty = true;
            }
        }
        self.desktop.changed.clear();
        for id in affected {
            self.desktop.views.get_mut(&id).unwrap().reasons |= damage;
        }
        Ok(())
    }

    pub(super) fn idle_inhibited(&self, now: Instant) -> Result<bool> {
        if !self.control.check_inhibitors() {
            return Ok(false);
        }
        for &id in self.desktop.views.keys() {
            let visible = match self.desktop.output_for(id) {
                Some(index) => self.desktop.outputs[index].connected,
                None => self.control.capture_in_use(CaptureSource::Virtual(id)),
            };
            if visible {
                let layout = self
                    .wm
                    .layout(&self.desktop.view_for(&self.control, id), now);
                if self
                    .desktop
                    .inhibitor_visible(&layout, id, |s| self.control.inhibits_idle(s))?
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(super) fn callbacks(
        &self,
        screens: &mut [Screen],
        now: Instant,
        interval: Option<Duration>,
        active_outputs: bool,
    ) -> Callbacks {
        let mut schedule = Callbacks::default();
        let mut normal = HashSet::new();
        let mut active = Vec::new();
        for (&id, view) in &self.desktop.views {
            let output = self.desktop.output_for(id);
            if let Some(i) = output {
                if !active_outputs || !self.desktop.outputs[i].connected {
                    continue;
                }
                schedule.physical.extend(
                    view.scene
                        .normal
                        .iter()
                        .chain(&view.scene.previews)
                        .cloned(),
                );
            } else if !self.controls.pending(id)
                && !self.control.waiting_for_copy(CaptureSource::Virtual(id))
            {
                continue;
            }
            normal.extend(&view.scene.normal);
            active.push((id, output, &view.scene));
        }
        for (id, output, scene) in active {
            let mut ready = false;
            for surface in &scene.previews {
                if output.is_none() && schedule.physical.contains(surface) {
                    continue;
                }
                let period = if normal.contains(surface) {
                    Some(Duration::ZERO)
                } else {
                    interval
                };
                if let Some(at) = WaylandControl::preview_deadline(surface, now, period) {
                    if at <= now {
                        schedule.due.insert(surface.clone());
                        ready = true;
                    } else {
                        schedule.wake = Some(schedule.wake.map_or(at, |prev| prev.min(at)));
                    }
                }
            }
            if let Some(i) = output {
                screens[i].dirty |= ready;
            } else if ready
                || scene.normal.difference(&schedule.physical).any(|s| {
                    WaylandControl::preview_deadline(s, now, Some(Duration::ZERO)).is_some()
                })
            {
                self.control
                    .damage_captures(Some(CaptureSource::Virtual(id)));
            }
        }
        schedule
    }
}
