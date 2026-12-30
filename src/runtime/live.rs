use super::*;

pub struct LiveSettings<'a> {
    pub shaders: &'a mut Vec<ShaderSource>,
    control: &'a mut WaylandControl,
    renderer: &'a mut Renderer,
    inputs: &'a mut [Input],
    controls: &'a control::Controls,
    seats: &'a mut Option<Vec<(usize, PhysicalSeat)>>,
}

impl LiveSettings<'_> {
    pub fn plan_physical_seats(&mut self, seats: &[PhysicalSeat]) -> Result<bool> {
        *self.seats = self.controls.physical_plan(seats)?;
        Ok(self.seats.is_some())
    }

    pub fn install(
        &mut self,
        old: &KeyboardConfig,
        next: &KeyboardConfig,
        shaders: Vec<ShaderSource>,
    ) -> Result<()> {
        let pending = (*self.shaders != shaders)
            .then(|| self.renderer.prepare_shaders(&shaders))
            .transpose()?;
        if old != next {
            self.control.update_keyboards(old, next)?;
            for input in &mut *self.inputs {
                input.set_repeat(next.repeat_delay_ms, next.repeat_rate);
            }
        }
        if let Some(pending) = pending {
            pending.install();
            *self.shaders = shaders;
        }
        Ok(())
    }
}

pub struct Reload {
    pub single_seat_apps: Vec<std::fs::Metadata>,
    pub mcp: bool,
    pub rd_server: Option<std::net::IpAddr>,
    pub restart: Vec<&'static str>,
    pub scheduling: Scheduling,
    pub thumbnail_fps: Option<u8>,
    pub changed: Vec<&'static str>,
    pub warning: Option<String>,
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    fn set_scheduling(&mut self, screens: &mut [Screen], next: Scheduling) -> Scheduling {
        if self.scheduling.outputs != next.outputs || self.scheduling.clients != next.clients {
            self.notified.clear();
            for (screen, config) in screens.iter_mut().zip(&next.outputs) {
                screen.clock.configure(config);
            }
        } else if self.scheduling != next {
            for state in self.notified.values_mut() {
                state.timer = None;
            }
        }
        std::mem::replace(&mut self.scheduling, next)
    }

    pub(super) fn apply_settings(
        &mut self,
        frames: &mut Frames<'_>,
        reload: &mut impl FnMut(&mut W, &mut LiveSettings) -> Result<Reload>,
    ) -> Result<()> {
        let screens = &mut frames.screens;
        // A completed submission no longer references the old shader set.
        if self.reload
            && frames.gpu.is_none()
            && self.inputs.iter().all(Input::idle)
            && self.routes.idle()
        {
            self.reload = false;
            self.control.cancel_schedule_preview();
            let (font, palette) = self.wm.label_style();
            let old_font = font.to_owned();
            let mut seats = None;
            let mut result = reload(
                &mut self.wm,
                &mut LiveSettings {
                    shaders: &mut self.shaders,
                    control: &mut self.control,
                    renderer: &mut self.renderer,
                    inputs: &mut self.inputs,
                    controls: &self.controls,
                    seats: &mut seats,
                },
            );
            if let Ok(update) = &mut result {
                if let Some(plan) = seats {
                    self.apply_physical_seats(plan)?;
                }
                self.clients.single_seat_apps = std::mem::take(&mut update.single_seat_apps);
                frames.original_schedule = None;
                self.set_scheduling(screens, std::mem::take(&mut update.scheduling));
                if !update.changed.is_empty() {
                    self.controls.set_mcp(update.mcp);
                    if update.changed.contains(&"rd_server") {
                        self.clients
                            .set_rd(update.rd_server, &mut self.notifications);
                    }
                    let (font, current) = self.wm.label_style();
                    if font != old_font || current.accent != palette.accent {
                        self.refresh_view_styles()?;
                    }
                    self.desktop.thumbnail_fps = update.thumbnail_fps;
                    self.management.changed = true;
                    self.desktop.dirty |= if update.changed.contains(&"shaders") {
                        Damage::OUTPUT
                    } else {
                        Damage::WM
                    };
                }
            }
            // inotify may have already applied and reported the dialog's
            // changes before SIGCHLD asks us to confirm the saved keymap.
            let confirming = self.refresh_shortcuts(result.is_ok());
            if !confirming
                || !result.as_ref().is_ok_and(|update| {
                    update.changed.is_empty()
                        && update.restart.is_empty()
                        && update.warning.is_none()
                })
            {
                self.notifications.report(result);
            }
        }
        if let Some(portal) = &mut self.portal {
            portal.show_next(&mut self.clients);
        }
        if !self.control.testing_schedule()
            && let Some(original) = frames.original_schedule.take()
        {
            self.set_scheduling(screens, original);
        }
        if let Some(mut next) = self.control.start_schedule_preview::<Scheduling>() {
            let mut active = self.scheduling.outputs.clone();
            axial_config::OutputConfig::update_sync(&mut active, &next.outputs);
            next.outputs = active;
            frames.original_schedule = Some(self.set_scheduling(screens, next));
        }

        Ok(())
    }
}
