use super::*;

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    // Only called from the single submission point, with no GPU work pending.
    pub(super) fn offscreen_target(
        &mut self,
        source: CaptureSource,
        size: [u32; 2],
    ) -> Result<RenderTargetId> {
        let publication = self.control.capture_generation(source);
        if let Some(entry) = self.offscreens.get(&source)
            && entry.size == size
            && entry.publication == publication
        {
            return Ok(entry.target);
        }
        if let Some(old) = self.offscreens.remove(&source) {
            self.renderer.remove_offscreen(old.target);
        }
        let target = if source.is_cursor() {
            self.renderer.create_transparent_offscreen(size)?
        } else {
            self.renderer.create_offscreen(size)?
        };
        self.offscreens.insert(
            source,
            Offscreen {
                publication,
                composition: None,
                size,
                target,
            },
        );
        Ok(target)
    }

    pub(super) fn collect_offscreens(&mut self) {
        self.offscreens.retain(|&source, entry| {
            // A local control socket can capture a Viewport without a Wayland publication.
            let live = match source {
                CaptureSource::Virtual(id) => self.desktop.views.contains_key(&id),
                source => {
                    self.control.capture_in_use(source)
                        && self.control.capture_generation(source) == entry.publication
                }
            };
            if !live {
                self.renderer.remove_offscreen(entry.target);
            }
            live
        });
    }

    pub(super) fn submit_image(
        &mut self,
        copy: &mut CopyBatch,
        target: RenderTargetId,
        list: &crate::draw::DrawList,
        time: f32,
        local: bool,
        front: Option<Front>,
    ) -> Result<bool> {
        let source = copy.source();
        let destination = if let Some(dst) = copy.gpu_destination() {
            let image = self
                .desktop
                .imports
                .get(&dst.dmabuf.weak())
                .ok_or_else(|| format!("Missing imported DMA-BUF for capture of {source:?}"))?;
            Some(image.attach(dst.clone(), false, None))
        } else {
            None
        };
        let viewport = match source {
            CaptureSource::Virtual(id) => Some(id),
            CaptureSource::Physical(i) => Some(self.desktop.outputs[i].viewport),
            CaptureSource::Window(_) | CaptureSource::Cursor(_) => None,
        };
        let composition = if let Some(id) = viewport {
            &mut self.desktop.viewport_mut(id).scene.composition
        } else {
            let capture = self.offscreens.get_mut(&source).unwrap_or_else(|| {
                panic!("Offscreen composition requested before allocating target {source:?}")
            });
            capture.composition.get_or_insert_default().as_mut()
        };
        let mut frame = self
            .renderer
            .prepare(composition, target, &list.items, list.cursor_start);
        match front {
            Some(Front::Debug(id)) => frame.mode = DrawMode::Damage(id),
            Some(Front::Reuse(id))
                if self.renderer.displays(id, frame.changes().revision())
                    && !list.surfaces.presentation_requested() =>
            {
                return Ok(false);
            }
            _ => {}
        }
        let regions = copy.copy_regions(frame.changes());
        if let Some(dst) = destination {
            self.renderer.render_to_dmabuf(frame, time, dst, &regions)
        } else if regions.is_empty() && !local {
            self.renderer.render(frame, time)
        } else {
            self.renderer
                .read_regions(frame, time, (!local).then_some(regions.as_slice()))
        }?;
        Ok(true)
    }

    fn pointer_captures(&mut self, now: Instant, changed: bool) -> PointerImages {
        let mut prepared = PointerImages::new();
        for (id, source, seat) in self.control.cursor_streams(changed) {
            let (image, list) = match self.capture_pointer(source, seat, now) {
                Ok(Some(pair)) => pair,
                Ok(None) => {
                    self.control.update_cursor_stream(id, None, false);
                    continue;
                }
                Err(e) => {
                    eprintln!("axial: stopping cursor capture: {e}");
                    self.control.stop_cursor_stream(id);
                    continue;
                }
            };
            let changed = self
                .offscreens
                .get(&id)
                .and_then(|entry| entry.composition.as_ref())
                .is_none_or(|scene| !scene.matches(&list.items, None, false));
            self.control.update_cursor_stream(id, Some(image), changed);
            if self.control.copy_request(id).is_some() {
                prepared.insert(id, (list, image.size));
            }
        }
        prepared
    }

    fn capture_image(
        &mut self,
        source: CaptureSource,
        now: Instant,
        time: f32,
        can_read: bool,
        mut pointers: PointerImages,
    ) -> Result<Option<CopyBatch>> {
        let mut copy = self
            .control
            .begin_copy(source, CapturePass::Offscreen { can_read });
        let submit: Result<()> = (|| {
            let (list, size) = match source {
                CaptureSource::Cursor(_) => pointers.remove(&source).ok_or_else(|| {
                    format!("Cursor capture {source:?} lost its prepared image before submission")
                })?,
                CaptureSource::Window(id) => {
                    let hit = if copy.cursor() == Some(true) && !self.control.locked() {
                        let layout = self.wm.layout(&self.desktop.view(&self.control), now);
                        self.desktop.hit(&layout, None)?
                    } else {
                        None
                    };
                    self.desktop.draw_window(WindowId(id), hit)?
                }
                _ => unreachable!(
                    "Window and cursor capture queue received viewport source {source:?}"
                ),
            };
            self.renderer.validate_viewport(size)?;
            let target = self.offscreen_target(source, size)?;
            self.submit_image(&mut copy, target, &list, time, false, None)?;
            self.grant_capture(&list.surfaces);
            self.control.begin_frame(source, list.surfaces);
            Ok(())
        })();
        match submit {
            Ok(()) => Ok(Some(copy)),
            // A failure arming completion after submit still leaves the GPU writing.
            Err(e) if self.renderer.in_flight().is_some() || is_device_lost(e.as_ref()) => {
                Err(format!(
                    "offscreen capture for {source:?} failed (pending GPU target {:?}): {e}",
                    self.renderer.in_flight()
                )
                .into())
            }
            Err(e) => {
                self.control.finish_copy(copy, None, None);
                eprintln!("axial: offscreen capture for {source:?} failed: {e}");
                Ok(None)
            }
        }
    }

    // Query use can only change after the previous submission has completed.
    pub(super) fn sync_timing(&mut self, requested: bool) -> Result<()> {
        if !self.stats_overlay && self.stats_csv.is_none() {
            match (requested, self.renderer.timing().is_some()) {
                (true, false) => {
                    if let Err(e) = self.renderer.enable_timing() {
                        if is_device_lost(e.as_ref()) {
                            return Err(e);
                        }
                        self.management.stop_stats(|_| true, &e.to_string());
                    }
                }
                (false, true) => self.renderer.disable_timing(),
                _ => {}
            }
        }

        Ok(())
    }

    // This is the only point where a batch of Wayland/WM updates can submit GPU work.
    pub(super) fn compose(
        &mut self,
        frames: &mut Frames<'_>,
        active: bool,
        now: Instant,
    ) -> Result<Option<Instant>> {
        let screens = &mut frames.screens;
        let scheduler = &mut frames.schedule;
        let margin = Duration::from_micros(self.scheduling.margin_us.get().into());
        let mut plans = demand::Plans::new();
        let changed = !self.desktop.dirty.is_empty();
        self.damage_views(screens, now, &mut plans)?;
        let pointers = self.pointer_captures(now, changed);
        let preview_interval = self
            .desktop
            .thumbnail_fps
            .filter(|&fps| fps > 0)
            .map(|fps| Duration::from_secs_f64(1. / f64::from(fps)));
        let started = Instant::now();
        let work = if self.stop || frames.gpu.is_some() {
            Next::Wait(None)
        } else {
            scheduler.next(
                self,
                screens,
                frames.kms.as_deref(),
                active,
                started,
                margin,
            )
        };

        let render_wake = match work {
            Next::Wait(at) => at,
            Next::Capture(source) => {
                if let Some(copy) = self.capture_image(
                    source,
                    now,
                    frames.start.elapsed().as_secs_f32(),
                    screens[0].can_read(),
                    pointers,
                )? {
                    if let Some(csv) = &mut self.stats_csv {
                        csv.submit(
                            format_args!("{source:?}"),
                            self.renderer
                                .timing()
                                .expect("offscreen CSV capture requires GPU timing"),
                            None,
                            Damage::CAPTURE,
                        )?;
                    }

                    frames.gpu = Some(Submission::new(started, copy, None, None));
                }
                Some(Instant::now())
            }
            Next::View { viewport, target } => {
                let plan = plans
                    .entry(viewport)
                    .or_insert_with(|| self.prepare(viewport, now));
                frames.gpu = self.submit_view(frames, viewport, target, plan, now, started)?;
                Some(Instant::now())
            }
        };
        // Confirm callbacks once, after a successful submission or an unchanged image.
        let callback_wake = self.callbacks(
            &frames.screens,
            Instant::now(),
            preview_interval,
            active,
            margin,
            &frames.schedule.jobs,
        );
        // Timings taken by the rendering path are already on the submit row.
        if let Some(csv) = &mut self.stats_csv {
            for (&id, plan) in &plans {
                plan.inspect(csv, id)?;
            }
        }
        let idle = self
            .control
            .idle_deadline(now, self.idle_inhibited(now, &plans)?);

        Ok([
            frames.gpu.as_ref().map(|j| j.deadline).or(render_wake),
            callback_wake,
            idle,
        ]
        .into_iter()
        .flatten()
        .min())
    }

    fn submit_view(
        &mut self,
        frames: &mut Frames<'_>,
        viewport: usize,
        target: Option<RenderTargetId>,
        plan: &mut demand::Prepared,
        now: Instant,
        started: Instant,
    ) -> Result<Option<Submission>> {
        let output = &frames.kms;
        let source = self.desktop.capture_source(viewport);
        let output_id = source.output();
        let screen = &mut frames.screens[output_id];
        let offscreen = target.is_none();
        // Only an offscreen copy of a physical output leaves presentation
        // and outstanding display damage to a separate submission.
        let publishes_frame = !offscreen || source.physical().is_none();
        let target = match target {
            Some(id) => Ok(id),
            None => self.offscreen_target(source, self.desktop.views[&viewport].size),
        };
        let layout = &plan.layout;
        let layout_time = plan.layout_time.take();
        let lock = source.physical().filter(|_| self.control.locked());
        let locked = lock.is_some();
        // Surface pixels alone cannot change the hit under a stationary pointer.
        if !locked
            && !offscreen
            && (layout.next_frame || self.desktop.views[&viewport].reasons != Damage::SURFACE)
        {
            for slot in 0..self.physical_seats.len() {
                let index = self.physical_seats[slot];
                if self.seat_viewport(index) == viewport {
                    self.with_seat(index, |rt| rt.refresh_pointer(layout))?;
                    self.drain_wayland()?;
                }
            }
        }
        let pass = if offscreen {
            CapturePass::Offscreen {
                can_read: screen.can_read(),
            }
        } else {
            CapturePass::Display
        };
        let mut copy = self.control.begin_copy(source, pass);
        let cursor = copy.cursor().unwrap_or(true);
        let gpu_copy = copy.gpu_destination().is_some();
        let camera = (!locked).then_some(layout.render_camera);
        let (mut list, draw_time) = plan.take_list(self, viewport, cursor, lock, now)?;
        let animate = list.animated();
        let view = &self.desktop.views[&viewport];
        if !locked && self.stats_overlay {
            let hz = source.physical().map(|_| screen.mode.refresh_millihz);
            list.insert_overlay(
                view.stats
                    .overlay(&self.renderer, viewport, view.size, hz)?,
            );
        }
        let time = frames.start.elapsed().as_secs_f32();
        let local = copy.can_share_local(pass) && self.controls.begin_capture(source, view.size);
        let capture = local || copy.cursor().is_some();
        let submission = target.and_then(|target| {
            let view = self.desktop.viewport_mut(viewport);
            let scene = &mut view.scene;
            scene.select_camera(camera);
            // The available back buffer can lag behind the image on screen.
            let displayed = output
                .as_deref()
                .and_then(|kms| kms.front_target(output_id))
                .map(|slot| screen.targets[slot]);
            let front =
                if scene.debug_damage && !locked && !local && !gpu_copy && copy.screenshot_only() {
                    displayed.map(Front::Debug)
                } else if !capture
                    && !offscreen
                    && !locked
                    && !animate
                    && view.reasons - Damage::INPUT == Damage::SURFACE
                    && self.control.visible(source) == Some(&list.surfaces)
                {
                    // Headless output draws into a single image.
                    displayed
                        .or_else(|| output.is_none().then_some(target))
                        .map(Front::Reuse)
                } else {
                    None
                };
            self.submit_image(&mut copy, target, &list, time, local, front)
        });
        match submission {
            Ok(false) => {
                self.control.unchanged(&list.surfaces);
                screen.clock.skip();
                self.desktop.viewport_mut(viewport).reasons = Damage::empty();
                screen.dirty = false;
                if let Some(csv) = &mut self.stats_csv {
                    csv.inspect(viewport, layout_time, draw_time)?;
                }
            }
            Ok(true) => {
                let view = self.desktop.viewport_mut(viewport);
                let mut reasons = view.reasons;
                if capture {
                    reasons |= Damage::CAPTURE;
                }
                if publishes_frame {
                    view.reasons = Damage::empty();
                    view.reasons.set(Damage::ANIMATION, animate);
                }
                view.stats.submitted += 1;
                let cpu = layout_time.zip(draw_time);
                if let Some(time) = self.renderer.timing() {
                    if self
                        .control
                        .pending_callbacks(&list.surfaces)
                        .next()
                        .is_some()
                    {
                        reasons |= Damage::CALLBACK;
                    }
                    if let Some(csv) = &mut self.stats_csv {
                        csv.submit(viewport, time, cpu, reasons)?;
                    }
                }
                let measure = ViewFrame {
                    viewport,
                    size: view.size,
                    reasons,
                    cpu,
                };
                if animate {
                    self.control.damage_captures(source, !list.next_frame);
                }
                if publishes_frame {
                    if offscreen {
                        self.grant_capture(&list.surfaces);
                    }
                    self.control.begin_frame(source, list.surfaces);
                }
                if !offscreen {
                    screen.dirty = animate;
                    screen
                        .clock
                        .submitted(self.renderer.submitted_at() - started);
                }

                return Ok(Some(Submission::new(
                    started,
                    copy,
                    self.control.lock_id(),
                    Some(measure),
                )));
            }
            Err(e) if self.renderer.in_flight().is_some() || is_device_lost(e.as_ref()) => {
                return Err(format!(
                    "viewport submission for {source:?} failed (pending GPU target {:?}): {e}",
                    self.renderer.in_flight()
                )
                .into());
            }
            Err(e) if capture => {
                self.control.finish_copy(copy, None, None);
                if gpu_copy {
                    eprintln!("axial: failed to copy into DMA-BUF: {e}");
                } else if local {
                    self.controls.complete(source, Err(e))?;
                } else {
                    screen.retry.failed("screen capture", source, e)?;
                }
            }
            Err(e) => {
                screen.dirty = true;
                screen.retry.failed("render", source, e)?;
            }
        }

        Ok(None)
    }
}

impl Submission {
    fn new(
        started: Instant,
        copy: CopyBatch,
        lock: Option<ObjectId>,
        measure: Option<ViewFrame>,
    ) -> Self {
        Self {
            started,
            deadline: Instant::now() + FRAME_TIMEOUT,
            copy,
            lock,
            revoked: false,
            measure,
        }
    }
}
