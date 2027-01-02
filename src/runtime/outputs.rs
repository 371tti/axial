use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionState {
    Inactive,
    Resumed,
    Active,
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    fn discover_outputs(&mut self, kms: &mut KmsOutput, screens: &mut Vec<Screen>) -> Result<()> {
        for port in kms.connectors()? {
            let readable = self.renderer.supports_backdrop();
            let result = output::add(&mut self.renderer, kms, &port, None, None, readable)
                .and_then(|display| {
                    let targets = display.targets;
                    self.add_screen(screens, display).inspect_err(|_| {
                        self.renderer.discard_new_scanout(targets);
                        kms.discard_last();
                    })
                });
            if let Err(e) = result {
                if is_device_lost(e.as_ref()) {
                    return Err(e);
                }
                crate::diagnostics::warn(format_args!("unavailable output {}: {e}", port.name));
            }
        }
        Ok(())
    }

    pub(super) fn add_screen(
        &mut self,
        screens: &mut Vec<Screen>,
        display: output::Display,
    ) -> Result<()> {
        let output::Display {
            name,
            mode,
            targets,
            origin,
        } = display;
        if self.desktop.viewport_id(&name).is_some() {
            return Err(format!("viewport {name} already exists").into());
        }
        let rotation = scanout_rotation(self.control.initial_transform(&name));
        let origin = origin.unwrap_or_else(|| {
            let x = self
                .desktop
                .outputs
                .iter()
                .map(|o| self.wm.viewport(o.viewport).end()[0])
                .max()
                .expect("Automatic connector placement requires an existing output to align with");
            [x, self.wm.viewport(0).origin()[1]]
        });
        let size = self.renderer.orient_scanout(targets, rotation);
        let view = self.desktop.prepare_viewport(
            &self.renderer,
            name,
            size,
            ViewportIcon::Physical,
            self.wm.label_style(),
        )?;
        let rect = axial_management::Rect::new(origin, size).ok_or("viewport outside World")?;
        self.control.add_output(&view.name, mode)?;
        let viewport = self.desktop.insert_output(view);
        self.management.changed = true;
        self.wm.set_viewport(viewport, rect);
        screens.push(Screen::new(mode, targets));
        Ok(())
    }

    fn resize_output(&mut self, i: usize, size: [u32; 2], time: u32) -> Result<()> {
        let id = self.desktop.outputs[i].viewport;
        let view = self.desktop.viewport_mut(id);
        view.size = size;
        let origin = self.wm.viewport(id).origin();
        self.wm.set_viewport(
            id,
            axial_management::Rect::new(origin, size).ok_or("resized viewport outside World")?,
        );
        self.repoint_agents(id, time)?;
        if self.desktop.active == id {
            self.motion(self.desktop.pointer, None, time)?;
        }
        self.desktop.dirty |= Damage::OUTPUT;
        Ok(())
    }

    fn disconnect_output(&mut self, i: usize, screen: &mut Screen) {
        log::warn!(target: "axial.report", "output {i} disconnected");
        self.control.disconnect_output(i);
        self.controls.stop_captures(Some(i), "output disconnected");
        self.desktop.outputs[i].connected = false;
        self.management.stop_stats(
            |id| id == self.desktop.outputs[i].viewport,
            "Output disconnected",
        );
        self.desktop
            .viewport_mut(self.desktop.outputs[i].viewport)
            .stats
            .reset_display();
        screen.clock.restart();
        screen.retry = Retry::default();
    }

    pub(super) fn update_session(&mut self, frames: &mut Frames<'_>) -> Result<SessionState> {
        let Some(kms) = frames.kms.as_deref_mut() else {
            return Ok(SessionState::Active);
        };
        if !kms.is_active() {
            frames.pause_deadline = None;
            return Ok(SessionState::Inactive);
        }
        // A VT switch to the current VT may succeed without a pause event.
        if let Some(deadline) = frames.pause_deadline {
            if !self.resumed && Instant::now() < deadline {
                return Ok(SessionState::Inactive);
            }
            frames.pause_deadline = None;
            self.resumed = true;
        }
        let screens = &mut frames.screens;
        let resumed = std::mem::take(&mut self.resumed);
        if resumed {
            kms.resume().map_err(|e| format!("VT resume failed: {e}"))?;
            self.desktop.dirty |= Damage::OUTPUT;
            for screen in screens.iter_mut() {
                for target in screen.targets {
                    self.renderer.invalidate(target);
                }
                screen.dirty = true;
                screen.clock.restart();
                if let Some(flip) = &mut screen.flip {
                    flip.deadline = Some(Instant::now() + FRAME_TIMEOUT);
                }
                screen.retry = Retry::default();
            }
        }
        if resumed || !self.devices.is_empty() {
            for event in std::mem::take(&mut self.devices) {
                kms.check_device(event)?;
                // Replugging the same mode in this batch cannot revive an old frame.
                for (i, screen) in screens.iter_mut().enumerate() {
                    if self.desktop.outputs[i].connected
                        && kms.connected_mode(i) != Some(screen.mode)
                    {
                        self.disconnect_output(i, screen);
                    }
                }
            }
            if self.auto_outputs {
                self.discover_outputs(kms, screens)?;
            }
        }

        Ok(if resumed {
            SessionState::Resumed
        } else {
            SessionState::Active
        })
    }

    fn refresh_outputs(
        &mut self,
        kms: &mut KmsOutput,
        screens: &mut [Screen],
        idle: bool,
        now: Instant,
        start: Instant,
    ) -> Result<()> {
        for (i, screen) in screens.iter_mut().enumerate() {
            if let Some(flip) = &mut screen.flip
                && flip.deadline.is_some_and(|at| now >= at)
            {
                kms.refresh_connector(i)?;
                if kms.connected_mode(i).is_some() {
                    return Err(format!(
                        "KMS page flip timed out on output {i}, refusing to reuse the target"
                    )
                    .into());
                }
                // Keep the scanout queued until a real flip arrives.
                flip.deadline = None;
                crate::diagnostics::warn(format_args!(
                    "output {i} disconnected with an outstanding flip"
                ));
                self.revoke_flip(i, screen);
            }
            // A replacement panel can have identical timings and a different pixel order.
            let connected = kms.connected_mode(i);
            if connected != Some(screen.mode) && self.desktop.outputs[i].connected {
                self.disconnect_output(i, screen);
                self.drain_wayland()?;
            }
            if idle && connected.is_none() {
                let change = kms.reconfigure(i, |info, route| {
                    output::allocate(
                        &self.renderer,
                        info,
                        route,
                        self.renderer.supports_backdrop(),
                    )
                });
                match change {
                    Ok(Some((mode, pair))) => {
                        let size = self.renderer.replace_scanout(screen.targets, pair);
                        self.resize_output(i, size, start.elapsed().as_millis() as u32)?;
                        eprintln!(
                            "axial: output {i} reconfigured to {}×{} at {} mHz",
                            mode.width, mode.height, mode.refresh_millihz
                        );
                    }
                    Ok(None) => (),
                    Err(e) if is_device_lost(e.as_ref()) => {
                        return Err(format!("GPU lost while reconfiguring output {i}: {e}").into());
                    }
                    Err(e) => {
                        crate::diagnostics::warn(format_args!(
                            "output {i} mode change failed: {e}"
                        ));
                    }
                }
            }
            if !self.desktop.outputs[i].connected
                && let Some(mode) = kms.connected_mode(i)
            {
                log::warn!(target: "axial.report", "output {i} reconnected: {}x{} {} mHz",
                    mode.width, mode.height, mode.refresh_millihz);
                self.control.reconnect_output(i, mode)?;
                screen.mode = mode;
                if let Some(flip) = &mut screen.flip {
                    flip.deadline = Some(Instant::now() + FRAME_TIMEOUT);
                }
                screen.clock.mode_changed(mode.refresh_millihz);
                self.desktop.outputs[i].connected = true;
                screen.dirty = true;
                screen.retry = Retry::default();
            }
            if self.desktop.outputs[i].connected {
                let rotation = scanout_rotation(self.control.output_transform(i));
                if self.renderer.rotation(screen.targets[0]) != rotation {
                    let size = self.renderer.orient_scanout(screen.targets, rotation);
                    self.resize_output(i, size, start.elapsed().as_millis() as u32)?;
                    screen.dirty = true;
                }
            }
        }

        self.relocate_seats(start)
    }

    fn relocate_seats(&mut self, start: Instant) -> Result<()> {
        if let Some(id) = self
            .desktop
            .outputs
            .iter()
            .find(|o| o.connected)
            .map(|o| o.viewport)
        {
            for slot in 0..self.physical_seats.len() {
                let index = self.physical_seats[slot];
                let viewport = self.seat_viewport(index);
                let output = self.desktop.output_for(viewport).ok_or_else(|| {
                    format!(
                        "hotplug found no output for physical seat {index} on viewport {viewport}"
                    )
                })?;
                if !self.desktop.outputs[output].connected && self.wm.can_switch_viewport(index) {
                    self.with_seat(index, |rt| -> Result<()> {
                        if !rt.control.pointer_is_grabbed() {
                            rt.switch_output(id)?;
                            rt.motion(
                                rt.input_target().1,
                                None,
                                start.elapsed().as_millis() as u32,
                            )?;
                        }
                        Ok(())
                    })?;
                }
            }
        }

        Ok(())
    }

    pub(super) fn update_outputs(
        &mut self,
        frames: &mut Frames<'_>,
        now: Instant,
        session: SessionState,
    ) -> Result<bool> {
        let active = session != SessionState::Inactive;
        if active && let Some(kms) = frames.kms.as_deref_mut() {
            self.refresh_outputs(
                kms,
                &mut frames.screens,
                frames.gpu.is_none(),
                now,
                frames.start,
            )?;
        }
        frames.flip_deadline = if active {
            frames
                .screens
                .iter()
                .filter_map(|s| s.flip.as_ref()?.deadline)
                .min()
        } else {
            None
        };
        // A disconnected output has no watchdog, but KMS still owns its flip.
        let waiting = (self.stop || self.pending_vt.is_some()) && frames.busy();
        if waiting {
            if frames.drain_deadline.is_some_and(|at| now >= at) {
                if self.stop {
                    return Err("timed out draining outstanding frames during shutdown".into());
                }
                eprintln!("axial: VT switch cancelled while waiting for outstanding frames");
                self.pending_vt = None;
                frames.drain_deadline = None;
                self.desktop.dirty |= Damage::OUTPUT;
            } else {
                frames.drain_deadline.get_or_insert(now + FRAME_TIMEOUT);
            }
        } else {
            frames.drain_deadline = None;
        }
        // Quiesce physical presentation before libseat can revoke DRM master.
        // Keep dispatching until submitted flips really retire.
        if active
            && !self.stop
            && !waiting
            && let Some(vt) = self.pending_vt.take()
            && let Some(kms) = frames.kms.as_deref_mut()
        {
            self.control.suspend_outputs();
            frames.pause_deadline = Some(match kms.switch_vt(vt) {
                Ok(()) => Instant::now() + Duration::from_secs(1),
                Err(e) => {
                    // switch_vt can fail after disabling one or more cards.
                    eprintln!("axial: cannot switch to tty{vt}: {e}");
                    self.resumed = true;
                    now
                }
            });
            return Ok(false);
        }
        if active && frames.gpu.is_none() {
            self.control.confirm_lock();
        }

        Ok(active)
    }
}
