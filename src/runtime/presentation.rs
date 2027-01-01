use super::*;

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    fn finish_offscreen(&mut self, copy: CopyBatch, frame: CompletedFrame) -> Result<()> {
        let now = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .into();
        let present =
            matches!(frame.target, RenderTargetId::Output(_)) || copy.source().physical().is_none();
        if let Some(result) = frame.readback {
            self.complete_capture((result, copy), now)?;
        } else {
            self.control.finish_copy(copy, Some(now), None);
        }
        if present {
            self.control.finish_frame(0, Some(now));
        }
        Ok(())
    }

    fn complete_capture(
        &mut self,
        (frame, copy): (Readback, CopyBatch),
        timestamp: Duration,
    ) -> Result<()> {
        let source = copy.source();
        let mut pending = Some(copy);
        let result = self.renderer.with_readback(frame, |id, parts| {
            self.control.finish_copy(
                pending
                    .take()
                    .expect("GPU readback can complete its Wayland copy batch only once"),
                Some(timestamp),
                Some(parts),
            );
            self.controls.complete(source, Ok((id, &parts[0].1)))
        });
        match result {
            Ok(done) => done,
            Err(e) => {
                if let Some(copy) = pending {
                    self.control.finish_copy(copy, None, None);
                }
                self.controls.complete(source, Err(e))
            }
        }
    }

    fn present(
        &mut self,
        kms: &mut KmsOutput,
        index: usize,
        screen: &mut Screen,
        job: Submission,
        frame: CompletedFrame,
    ) -> Result<()> {
        if let Err(error) = kms.present(index, usize::from(frame.target == screen.targets[1])) {
            self.desktop
                .viewport_mut(self.desktop.outputs[index].viewport)
                .stats
                .discarded += 1;
            self.discard_output(index, screen, job.copy);
            // Permission can be revoked just before libseat reports pause.
            if !matches!(
                Errno::from_raw(error.raw_os_error().unwrap_or(0)),
                Errno::EBUSY | Errno::EAGAIN | Errno::EACCES | Errno::EPERM
            ) {
                kms.refresh_connector(index)?;
                if kms.connected_mode(index).is_some() {
                    return Err(format!(
                        "atomic KMS commit failed on output {index} ({}x{}): {error}",
                        screen.mode.width, screen.mode.height
                    )
                    .into());
                }
            }
            return screen
                .retry
                .failed("KMS present", CaptureSource::Physical(index), error);
        }
        self.control.queue_flip(index);
        screen.flip = Some(Flip {
            deadline: Some(Instant::now() + FRAME_TIMEOUT),
            presentation: Some(Presentation {
                timing: self.renderer.timing(),
                lock: job.lock,
                readback: frame.readback.map(|frame| (frame, job.copy)),
            }),
        });
        screen
            .clock
            .complete(frame.submitted_at, Instant::now(), false);
        Ok(())
    }

    fn discard_output(&mut self, index: usize, screen: &mut Screen, copy: CopyBatch) {
        self.control.finish_frame(index, None);
        screen.dirty = true;
        self.cancel_copy(copy);
    }

    fn cancel_copy(&mut self, copy: CopyBatch) {
        self.controls.cancel_capture(copy.source());
        self.control.finish_copy(copy, None, None);
    }

    pub(super) fn revoke_flip(&mut self, index: usize, screen: &mut Screen) {
        if let Some(presentation) = screen
            .flip
            .as_mut()
            .and_then(|flip| flip.presentation.take())
        {
            self.desktop
                .viewport_mut(self.desktop.outputs[index].viewport)
                .stats
                .discarded += 1;
            self.control.cancel_flip(index);
            if let Some((_, copy)) = presentation.readback {
                self.cancel_copy(copy);
            }
        }
    }

    // Revocation is permanent even if the same mode or lock owner returns.
    // Both GPU and KMS buffers still have to retire.
    pub(super) fn revalidate_frames(
        &mut self,
        gpu: &mut Option<Submission>,
        screens: &mut [Screen],
        kms: Option<&KmsOutput>,
        same_session: bool,
    ) {
        let current = |rt: &Self, i: usize, screen: &Screen, lock: &Option<ObjectId>| {
            same_session
                && rt.desktop.outputs[i].connected
                && rt.control.lock_id() == *lock
                && kms.is_none_or(|kms| {
                    kms.connected_mode(i) == Some(screen.mode)
                        && rt.renderer.rotation(screen.targets[0])
                            == scanout_rotation(rt.control.output_transform(i))
                })
        };
        if kms.is_some() {
            for (i, screen) in screens.iter_mut().enumerate() {
                if let Some(p) = screen
                    .flip
                    .as_ref()
                    .and_then(|flip| flip.presentation.as_ref())
                    && !current(self, i, screen, &p.lock)
                {
                    self.revoke_flip(i, screen);
                }
            }
        }
        if let Some(job) = gpu
            && let Some(i) = job.copy.source().physical()
        {
            job.revoked |= self.pending_vt.is_some() || !current(self, i, &screens[i], &job.lock);
        }
    }

    pub(super) fn poll_submission(
        &mut self,
        gpu: &mut Option<Submission>,
        now: Instant,
        notified: bool,
    ) -> Result<Option<(Submission, CompletedFrame)>> {
        let Some(job) = gpu else {
            return Ok(None);
        };
        let expired = now >= job.deadline;
        // The result is enqueued before the ping. On timeout, check it even
        // when dispatch has not seen the ping yet.
        if (notified || expired)
            && let Some(done) = self
                .renderer
                .poll_completion()
                .map_err(|e| format!("GPU completion for {:?}: {e}", job.copy.source()))?
        {
            return Ok(Some((
                gpu.take().expect(
                    "GPU completion requires the outstanding submission checked before polling",
                ),
                done,
            )));
        }
        if expired {
            return Err(format!(
                "GPU completion timed out after {FRAME_TIMEOUT:?} for {:?}, refusing to reuse the target",
                job.copy.source()
            )
            .into());
        }
        Ok(None)
    }

    pub(super) fn retire_frames(
        &mut self,
        frames: &mut Frames<'_>,
        now: Instant,
        session: outputs::SessionState,
        sources: Wake,
    ) -> Result<()> {
        self.revalidate_frames(
            &mut frames.gpu,
            &mut frames.screens,
            frames.kms.as_deref(),
            session == outputs::SessionState::Active,
        );
        let drain_expired = frames.drain_deadline.is_some_and(|at| now >= at);
        let poll_all = drain_expired || frames.flip_deadline.is_some_and(|at| now >= at);
        if let Some(kms) = frames.kms.as_deref_mut() {
            self.receive_flips(kms, &mut frames.screens, poll_all)?;
        }
        if let Some((job, completed)) = self.poll_submission(
            &mut frames.gpu,
            now,
            drain_expired || sources.contains(Wake::GPU),
        )? {
            self.record_completion(&job, &completed)?;
            self.finish_submission(frames, job, completed)?;
        }
        Ok(())
    }

    fn receive_flips(
        &mut self,
        kms: &mut KmsOutput,
        screens: &mut [Screen],
        poll_all: bool,
    ) -> Result<()> {
        // Readiness may have arrived while dispatch was handling other sources.
        if poll_all {
            self.drm_ready.clear();
            self.drm_ready.extend(0..kms.event_fds().len());
        }
        while let Some(card) = self.drm_ready.pop() {
            for (index, timestamp, sequence) in kms.receive_page_flips(card, poll_all)? {
                let flip = screens[index].flip.take().ok_or_else(|| {
                    format!(
                        "KMS output {index} delivered PageFlip {sequence} without a queued frame"
                    )
                })?;
                let Some(flip) = flip.presentation else {
                    // KMS released the old front. This flip predates the current output.
                    screens[index].dirty = true;
                    continue;
                };
                let stamp: Duration = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                    .now()
                    .into();
                screens[index]
                    .clock
                    .presented(Instant::now() - stamp.saturating_sub(timestamp));
                let id = self.desktop.outputs[index].viewport;
                if let Some(submission) = flip.timing
                    && let Some(csv) = &mut self.stats_csv
                {
                    csv.flip(
                        id,
                        submission.frame_id,
                        timestamp,
                        screens[index].mode.refresh_millihz,
                    )?;
                }
                self.desktop
                    .viewport_mut(id)
                    .stats
                    .flip(flip.timing, timestamp);
                self.control.covered(index, flip.lock);
                self.control.finish_flip(index, timestamp, sequence);
                if let Some(result) = flip.readback {
                    self.complete_capture(result, timestamp)?;
                }
                screens[index].retry = Retry::default();
            }
        }

        Ok(())
    }

    fn record_completion(&mut self, job: &Submission, completed: &CompletedFrame) -> Result<()> {
        let timing = self.renderer.timing();
        if let (Some(csv), Some(time)) = (&mut self.stats_csv, timing) {
            csv.complete(time.frame_id, completed.gpu_time)?;
        }
        if let Some(frame) = &job.measure
            && let Some(view) = self.desktop.views.get_mut(&frame.viewport)
        {
            view.stats.completed += 1;
            view.stats.discarded += u64::from(job.revoked);
            if let Some(time) = timing {
                let (layout, list) = frame.cpu.expect(
                    "timed viewport submission is missing its layout and draw-list measurements",
                );
                let metrics = crate::stats::Frame {
                    submission: time,
                    gpu: completed.gpu_time,
                    layout,
                    list,
                    reasons: frame.reasons,
                    size: frame.size,
                };
                if self.stats_overlay {
                    view.stats.complete(&metrics);
                }
                self.management.record_frame(frame.viewport, &metrics);
            }
        }

        Ok(())
    }

    fn finish_submission(
        &mut self,
        frames: &mut Frames<'_>,
        job: Submission,
        completed: CompletedFrame,
    ) -> Result<()> {
        let submitted = completed.submitted_at;
        match completed.target {
            RenderTargetId::Output(_) => {
                let index = job.copy.source().output();
                let screen = &mut frames.screens[index];
                if job.revoked {
                    self.discard_output(index, screen, job.copy);
                } else if let Some(kms) = frames.kms.as_deref_mut() {
                    self.present(kms, index, screen, job, completed)?;
                } else {
                    self.finish_offscreen(job.copy, completed)?;
                    screen.clock.complete(submitted, Instant::now(), true);
                    self.control.covered(index, job.lock);
                    screen.retry = Retry::default();
                }
            }
            RenderTargetId::Offscreen(_) if job.revoked => {
                self.control.finish_copy(job.copy, None, None);
            }
            RenderTargetId::Offscreen(_) => {
                self.finish_offscreen(job.copy, completed)?;
                frames.schedule.capture.observe(job.started.elapsed());
            }
        }
        Ok(())
    }
}
