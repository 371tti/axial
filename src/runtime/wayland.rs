use super::*;

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn start_xwayland(&mut self, event_loop: &EventLoop<'_, Self>) -> Result<()> {
        match self.control.start_xwayland() {
            Ok((display, fd)) => {
                eprintln!("Axial X11 display {display}");
                self.clients.x11 = Some(display);
                event_loop.handle().insert_source(
                    Generic::new(fd, Interest::READ, Mode::Level),
                    |_, _, rt| {
                        rt.wake |= Wake::WAYLAND;
                        let running = rt.control.dispatch_x11();
                        rt.process(|rt| rt.drain_wayland());
                        Ok(if running {
                            PostAction::Continue
                        } else {
                            PostAction::Remove
                        })
                    },
                )?;
            }
            Err(e) => self.notifications.show("X11 disabled", e.to_string()),
        }
        Ok(())
    }

    fn window_seat(&self, id: WindowId) -> usize {
        let top = &self.desktop.windows()[&id];
        let focused = |surface: &WlSurface| {
            self.control
                .toplevel_seat(surface)
                .and_then(|name| self.assigned_seat(name))
        };
        focused(top.wl_surface())
            .or_else(|| {
                let (parent, _) = self.desktop.view(&self.control).parent(id)?;
                focused(self.desktop.windows()[&parent].wl_surface())
                    .or_else(|| self.window_seats.get(&parent).copied())
            })
            .or_else(|| self.window_seats.get(&id).copied())
            .unwrap_or(0)
    }

    pub fn drain_wayland(&mut self) -> Result<()> {
        let mut popups = Vec::new();
        let mut initial = Vec::new();
        let mut updates = Vec::new();
        let mut layers_changed = false;
        // Rejecting an upload can enqueue the client's destruction events.
        // Apply those before passing any of this batch to the WM.
        while let Some(event) = self.control.next_event() {
            let id = |surface: &_| self.desktop.id(surface);
            match event {
                WlEvent::SystemBell => self.clients.ring(),
                WlEvent::LockChanged => {
                    if self.control.locked()
                        && let Some(portal) = &mut self.portal
                    {
                        portal.lock(&mut self.clients);
                    }
                    self.lock_changed()?;
                    layers_changed = true;
                }
                WlEvent::ToplevelCreated(top) if top.wl_surface().is_alive() => {
                    let seat = top
                        .pid(&self.control.display_handle())
                        .and_then(|pid| self.clients.process_seat(pid, &self.control));
                    let seat = self.control.launch_seat(seat).unwrap_or(0);
                    // X11 association may arrive after the first Wayland commit.
                    let mapped =
                        matches!(&top, Toplevel::X11(..)) && self.desktop.mapped(top.wl_surface());
                    let window = self.desktop.create(top)?;
                    self.window_seats.insert(window, seat);
                    updates.push((seat, Event::WindowCreated(window)));
                    if mapped {
                        updates.push((seat, Event::WindowMapped(window)));
                    }
                }
                WlEvent::X11Ready => {
                    if let Err(e) = self.clients.connect_xim() {
                        eprintln!("axial: connecting XIM: {e}");
                    }
                }
                WlEvent::X11Stopped => {
                    self.clients.x11 = None;
                    self.notifications.show(
                        "Xwayland stopped",
                        "Wayland applications remain available. Log in again to restart Xwayland."
                            .into(),
                    );
                }
                WlEvent::X11Popup(root, placement) => {
                    let popups = &mut self.desktop.x11_popups;
                    if let Some((parent, offset)) = placement {
                        // Repositioning a menu must not lift it above its submenu.
                        if let Some(entry) = popups.iter_mut().find(|(_, p, _)| *p == root) {
                            *entry = (parent, root, offset);
                        } else {
                            popups.push((parent, root, offset));
                        }
                    } else {
                        popups.retain(|(_, p, _)| *p != root);
                    }
                    self.desktop.dirty |= Damage::TREE;
                }
                WlEvent::ToplevelCreated(_) => {}
                WlEvent::InitialConfigure(top) => initial.push(top),
                WlEvent::ToplevelDestroyed(top) => {
                    let Some(window) = self.desktop.remove_window(&top) else {
                        continue;
                    };
                    self.window_seats.remove(&window);
                    self.management.forget(window.get());
                    updates.push((0, Event::WindowDestroyed(window)));
                }
                WlEvent::ImportDmabuf(buffer, notifier) => {
                    match self.desktop.import(&self.renderer, buffer) {
                        Ok(()) => WaylandControl::dmabuf_imported(notifier),
                        Err(error) => {
                            notifier.failed();
                            if is_device_lost(error.as_ref()) {
                                return Err(error);
                            }
                            eprintln!("axial: cannot import DMA-BUF: {error}");
                        }
                    }
                }
                WlEvent::ReloadSettings => self.reload = true,
                WlEvent::Popup(request) => popups.push(request),
                WlEvent::LayersChanged => {
                    layers_changed = true;
                    self.desktop.dirty |= Damage::TREE;
                }
                WlEvent::SurfaceCommitted(commit) => {
                    let response = commit.after_callback.and_then(|sent| {
                        self.notified
                            .get_mut(&commit.surface)
                            .map(|state| (state, sent))
                    });
                    if let Some(event) = self.desktop.commit(
                        &self.renderer,
                        &mut self.control,
                        commit,
                        self.stats_csv.as_mut(),
                    )? {
                        updates.push((0, event));
                    }
                    if let Some((state, sent)) = response {
                        state.observe(sent);
                    }
                }
                WlEvent::SurfaceDestroyed(surface) => {
                    self.notified.remove(&surface);
                    self.captured.remove(&surface);
                    self.desktop.destroy_surface(&surface);
                    self.controls.surface_destroyed(&surface);
                }
                WlEvent::ActivationRequested(name, surface) => {
                    let (Some(seat), Some(window)) = (self.assigned_seat(&name), id(&surface))
                    else {
                        continue;
                    };
                    // Before first map, an activation identifies the launch seat.
                    // Do not move that seat's camera to an unplaced window.
                    if !self.desktop.mapped(&surface)
                        || updates
                            .iter()
                            .any(|(_, e)| matches!(e, Event::WindowMapped(id) if *id == window))
                    {
                        self.window_seats.insert(window, seat);
                    } else {
                        updates.push((seat, Event::WindowActivateRequested(window)));
                    }
                }
                WlEvent::CursorImageChanged(seat, image) => {
                    if self.assigned_seat(&seat) == Some(0) {
                        self.desktop.cursor = image;
                    } else {
                        self.controls.cursor(&seat, image);
                    }
                    self.desktop.dirty |= Damage::CURSOR;
                }
                WlEvent::TreeChanged => self.desktop.dirty |= Damage::TREE,
                WlEvent::DragRequest(name, top, button, pointer, edges) => {
                    if let (Some(seat), Some(window)) = (self.assigned_seat(&name), id(&top)) {
                        updates.push((
                            seat,
                            Event::WindowDragRequest {
                                window,
                                button,
                                pointer,
                                edges,
                            },
                        ));
                    }
                }
                WlEvent::ToplevelRequest(top, request) => {
                    if let Some(window) = id(&top) {
                        updates.push((0, Event::WindowRequest(window, request)));
                    }
                }
            }
        }
        self.deliver_updates(updates, layers_changed)?;
        // Resolve launch seat, layer reservations and client size hints before
        // the first configure, so the client can allocate the right buffer.
        for top in initial {
            let Some(id) = self.desktop.id(top.wl_surface()) else {
                continue;
            };
            if top.is_initial_configure_sent() {
                continue;
            }
            let viewport = self.seat_viewport(self.window_seat(id));
            let desktop = self.desktop.view_for(&self.control, viewport);
            if let Some([w, h]) = self.wm.initial_size(&desktop, id) {
                top.with_pending_state(|state| {
                    state.size.get_or_insert((w as i32, h as i32).into());
                });
            }
            top.send_configure();
        }
        // Configure after applying this batch, including a newly mapped parent.
        for popup in popups {
            let Some(id) = self.desktop.id(&popup.root) else {
                continue;
            };
            let seat = self
                .control
                .popup_grab_seat(&popup)
                .and_then(|name| self.assigned_seat(name))
                .unwrap_or_else(|| self.window_seat(id));
            let viewport = self.seat_viewport(seat);
            let layout = self.render_layout(viewport, Instant::now());
            let size = self.desktop.views[&viewport].size;
            popup.configure(self.desktop.popup_bounds(&layout, id, size)?);
        }
        self.desktop.detached.clear();
        if layers_changed {
            self.refresh_all_focus();
        }
        if self.control.locked() && self.control.selected_seat() == 0 {
            for slot in 0..self.physical_seats.len() {
                let index = self.physical_seats[slot];
                self.with_seat(index, Self::lock_focus);
            }
        }
        // Hit-test against all committed geometry and lock changes in this batch.
        while let Some((name, surface, local)) = self.control.take_pointer_warp() {
            if let Some(seat) = self.assigned_seat(&name) {
                self.with_seat(seat, |rt| rt.warp_pointer(surface, local))?;
            }
        }
        Ok(())
    }

    fn deliver_updates(
        &mut self,
        updates: Vec<(usize, Event)>,
        layers_changed: bool,
    ) -> Result<()> {
        if layers_changed {
            for (&viewport, view) in &mut self.desktop.views {
                let output = self
                    .desktop
                    .outputs
                    .iter()
                    .position(|o| o.viewport == viewport);
                view.layer_placements = self.control.mapped_layers(viewport, output);
            }
        }
        // The view passed to WM includes every applied member of a synchronized tree.
        for (mut seat, event) in updates {
            if let Event::WindowCreated(id)
            | Event::WindowMapped(id)
            | Event::WindowRequest(
                id,
                ToplevelRequest::Maximized(_)
                | ToplevelRequest::Fullscreen(_)
                | ToplevelRequest::Resize(_),
            ) = event
            {
                if !self.desktop.windows().contains_key(&id) {
                    continue;
                }
                seat = self.window_seat(id);
                if matches!(event, Event::WindowMapped(_)) {
                    self.control.map_x11(&self.desktop.windows()[&id]);
                    self.window_seats.insert(id, seat);
                }
            }
            self.with_seat(seat, |rt| -> Result<()> {
                if rt.current(event) {
                    rt.update(event)?;
                }
                Ok(())
            })?;
        }
        while let Some(name) = self
            .control
            .take_drag_placement(|root| self.desktop.mapped(root))
        {
            if let Some(seat) = self.assigned_seat(&name) {
                self.with_seat(seat, Self::place_dragged_window)?;
            }
        }
        Ok(())
    }

    fn current(&self, event: Event) -> bool {
        match event {
            Event::WindowCreated(w)
            | Event::WindowRequest(
                w,
                ToplevelRequest::Maximized(_) | ToplevelRequest::Fullscreen(_),
            )
            | Event::WindowDragRequest { window: w, .. } => self.desktop.windows().contains_key(&w),
            Event::WindowActivateRequested(_)
                if self.input_locked()
                    || self.control.keyboard_is_grabbed()
                    || self.control.pointer_is_grabbed()
                    || self.desktop.views[&self.input_target().0]
                        .exclusive_layer(self.control.selected_seat())
                        .is_some() =>
            {
                false
            }
            Event::WindowActivateRequested(w)
            | Event::WindowRequest(w, _)
            | Event::WindowMapped(w) => self
                .desktop
                .windows()
                .get(&w)
                .is_some_and(|top| self.desktop.mapped(top.wl_surface())),
            Event::WindowUnmapped(w) => self
                .desktop
                .windows()
                .get(&w)
                .is_some_and(|top| !self.desktop.mapped(top.wl_surface())),
            _ => true,
        }
    }

    pub fn update(&mut self, event: Event) -> Result<InputDisposition> {
        let desktop = self.desktop.view_for(&self.control, self.input_target().0);
        let response = self.wm.update(&desktop, event);
        let input = self.apply_response(response)?;
        if let Event::WindowDestroyed(id) | Event::WindowUnmapped(id) = event {
            self.clear_window_focus(id)?;
        }
        Ok(input)
    }

    pub(super) fn apply_response(&mut self, response: WmResponse) -> Result<InputDisposition> {
        self.management.changed |= response.redraw || !response.actions.is_empty();
        if response.redraw {
            self.desktop.dirty |= Damage::WM;
        }
        for action in response.actions {
            match action {
                Action::Media(key) => self.media.send(key),
                Action::Management(mode) => {
                    if let Err(e) = self.open_management(&mode) {
                        eprintln!("axial: window management: {e}");
                    }
                }
                Action::Screenshot(editor) => {
                    let source = self.desktop.capture_source(self.input_target().0);
                    if let Err(error) = self.clients.screenshot(&mut self.control, source, &editor)
                    {
                        eprintln!("axial: screenshot: {error}");
                    }
                }
                Action::Launch(argv) => {
                    if let Err(error) = self.clients.launch_for(&argv, &mut self.control) {
                        eprintln!("axial: {error}");
                    }
                }
                Action::Minimized(id, minimized) => {
                    let top = self.desktop.toplevel(id)?;
                    self.control.set_minimized(top, minimized);
                    if minimized {
                        self.clear_window_focus(id)?;
                    }
                }
                Action::Focus(target) => self.focus(target)?,
                Action::Configure(id, req) => self.control.configure(
                    self.desktop.toplevel(id)?,
                    req.size,
                    req.maximized,
                    req.fullscreen,
                    req.resizing,
                )?,
                Action::Close(id, mode) => self.close_window(id, mode)?,
                Action::NextSeat(key) => {
                    if let Some(seat) = self.routes.cycle(self.control.selected_seat(), key) {
                        self.notifications
                            .show("Shared keyboard", self.seat_label(seat));
                    }
                }
                Action::HoldClose(id) => {
                    let seat = self.control.selected_seat();
                    self.inputs[seat].arm_close(id);
                }
            }
        }
        Ok(response.input)
    }

    pub(crate) fn switch_output(&mut self, viewport: usize) -> Result<()> {
        let index = self.control.selected_seat();
        if index == 0 {
            self.desktop.active = viewport;
        }
        self.assign_viewport(index, Some(viewport))?;
        self.refresh_focus();
        Ok(())
    }

    pub(crate) fn claim_input(&mut self, surface: &WlSurface, time: u32) -> bool {
        let Ok(displaced) = self.control.claim_input(surface, time) else {
            return false;
        };
        if let Some(old) = displaced
            && let Some(window) = self.inputs[old].window
            && let Some(top) = self.desktop.windows().get(&window)
            && top.wl_surface().id().same_client_as(&surface.id())
        {
            self.inputs[old].window = None;
            self.inputs[old].close_hold = None;
            if top.wl_surface() != surface && !self.control.focused_elsewhere(top.wl_surface()) {
                self.control.activate(top, false);
            }
            self.desktop.dirty |= Damage::WM;
        }
        true
    }

    pub(super) fn focus(&mut self, id: Option<WindowId>) -> Result<()> {
        if self.input_locked() || self.control.keyboard_is_grabbed() {
            return Ok(());
        }
        let seat = self.control.selected_seat();
        let next = id.map(|id| self.desktop.toplevel(id)).transpose()?;
        if next.is_some_and(|top| !self.desktop.surfaces.contains_key(top.wl_surface())) {
            return Err("WM tried to focus an unmapped window".into());
        }
        let target = next.map(|top| top.wl_surface().clone());
        if let Some(surface) = &target {
            let time = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                .now()
                .as_millis();
            if !self.claim_input(surface, time) {
                return Ok(());
            }
        }
        self.inputs[seat].window = id;
        if let Some(id) = id {
            self.window_seats.insert(id, seat);
            self.management.focused(seat, id.get());
        }
        let layer = self.desktop.views[&self.input_target().0]
            .exclusive_layer(self.control.selected_seat());
        self.set_focus(layer.or(target));
        Ok(())
    }

    pub(crate) fn set_focus(&mut self, target: Option<WlSurface>) {
        if self.input_locked() {
            return;
        }
        let old = self.control.keyboard_focus();
        if old == target {
            return;
        }
        self.inputs[self.control.selected_seat()].close_hold = None;
        for (root, active) in [(old.as_ref(), false), (target.as_ref(), true)] {
            if let Some(root) = root
                && let Some(id) = self.desktop.id(root)
                && (active || !self.control.focused_elsewhere(root))
            {
                self.control.activate(&self.desktop.windows()[&id], active);
            }
        }
        self.control.focus(target);
        self.desktop.dirty |= Damage::WM;
    }
}
