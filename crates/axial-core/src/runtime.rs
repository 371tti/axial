use std::{
    collections::HashMap,
    error::Error,
    time::{Duration, Instant},
};

use axial_wl::{
    KmsOutput, ScanoutTarget, Session, WaylandControl, WaylandDisplaySource, WlEvent,
    discover_outputs,
};
use smithay::{
    backend::{
        input::{
            AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event as InputEventTrait,
            InputEvent, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
        },
        session::Event as SessionEvent,
    },
    input::pointer::AxisFrame,
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_server::protocol::wl_surface::WlSurface,
    },
    wayland::shell::xdg::ToplevelSurface,
};

use crate::{
    Action, Core, Event, InputDisposition, RenderTargetId, RenderTargetInfo, WindowId,
    WindowManager,
};

const MAX_ATTEMPTS: u8 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(16);

pub fn run(wm: impl WindowManager + 'static) -> Result<(), Box<dyn Error>> {
    let shaders = wm.shaders();
    let candidates = discover_outputs()?;
    if candidates.is_empty() {
        return Err("no connected DRM output found".into());
    }
    let mut session = Session::new()?;
    if !session.is_active() {
        return Err("Wayland session is not active".into());
    }

    let mut last_error = None;
    for candidate in candidates {
        let size = candidate.size();
        let (major, minor) = candidate.drm_device();
        let mut core = match Core::new_for_drm(size, major, minor) {
            Ok(core) => core,
            Err(error) => {
                last_error = Some(error);
                continue;
            }
        };
        for shader in shaders {
            core.register_shader(*shader)?;
        }
        let input = session.input_backend()?;
        let session_notifier = session.take_notifier()?;
        let targets = [
            scanout_target(core.export_target(RenderTargetId::FIRST)?),
            scanout_target(core.export_target(RenderTargetId::SECOND)?),
        ];
        let (output, mode) = KmsOutput::new(session, candidate, targets)?;
        return run_output(core, wm, output, mode, input, session_notifier);
    }
    if let Some(error) = last_error {
        return Err(error);
    }
    Err("no Vulkan-compatible DRM output found".into())
}

fn scanout_target(target: RenderTargetInfo) -> ScanoutTarget {
    ScanoutTarget {
        fd: target.fd,
        size: target.size,
        format: target.format,
        modifier: target.modifier,
        pitch: target.pitch,
        offset: target.offset,
    }
}

fn run_output<W: WindowManager + 'static>(
    core: Core,
    wm: W,
    mut output: KmsOutput,
    mode: axial_wl::OutputMode,
    input: smithay::backend::libinput::LibinputInputBackend,
    session_notifier: smithay::backend::session::libseat::LibSeatSessionNotifier,
) -> Result<(), Box<dyn Error>> {
    let (display, clients, control) = WaylandDisplaySource::new(mode)?;
    let socket_name = clients.socket_name().to_string_lossy().into_owned();
    let event_fd = output.take_event_fd()?;
    let mut runtime = Runtime {
        core,
        wm,
        output,
        control,
        windows: HashMap::new(),
        toplevels: HashMap::new(),
        key_forwarding: HashMap::new(),
        button_forwarding: HashMap::new(),
        pointer_position: [0.0, 0.0],
        gpu_in_flight: false,
        poll_timer_scheduled: false,
        retry_after: None,
        retry_count: 0,
        error: None,
    };
    let mut event_loop = EventLoop::<Runtime<W>>::try_new()?;
    let handle = event_loop.handle();
    let signal = event_loop.get_signal();

    let callback_handle = handle.clone();
    let callback_signal = signal.clone();
    handle.insert_source(display, move |events, _, runtime| {
        if let Err(error) = runtime.handle_wayland(events) {
            runtime.fail(error, &callback_signal);
            return;
        }
        if let Err(error) = runtime.submit_if_possible() {
            runtime.fail(error, &callback_signal);
            return;
        }
        schedule_gpu_poll(&callback_handle, &callback_signal, runtime);
    })?;

    handle.insert_source(clients, |_, _, _| {})?;

    let input_handle = handle.clone();
    let callback_signal = signal.clone();
    handle.insert_source(input, move |event, _, runtime| {
        if let Err(error) = runtime.handle_input(event) {
            runtime.fail(error, &callback_signal);
            return;
        }
        if let Err(error) = runtime.submit_if_possible() {
            runtime.fail(error, &callback_signal);
        }
        schedule_gpu_poll(&input_handle, &callback_signal, runtime);
    })?;

    let callback_signal = signal.clone();
    handle.insert_source(session_notifier, move |event, _, runtime| {
        if matches!(event, SessionEvent::PauseSession) {
            runtime.fail("libseat session paused".into(), &callback_signal);
        }
    })?;

    let callback_handle = handle.clone();
    let callback_signal = signal.clone();
    handle.insert_source(
        Generic::new(event_fd, Interest::READ, Mode::Level),
        move |_, _, runtime| {
            if let Err(error) = runtime.handle_page_flip() {
                runtime.fail(error, &callback_signal);
                return Ok(PostAction::Continue);
            }
            if let Err(error) = runtime.submit_if_possible() {
                runtime.fail(error, &callback_signal);
                return Ok(PostAction::Continue);
            }
            schedule_gpu_poll(&callback_handle, &callback_signal, runtime);
            Ok(PostAction::Continue)
        },
    )?;

    if let Err(error) = runtime.submit_if_possible() {
        runtime.error = Some(error);
        signal.stop();
    }
    schedule_gpu_poll(&handle, &signal, &mut runtime);
    eprintln!("Axial listening on {socket_name}");
    let run_result = event_loop.run(None, &mut runtime, |_| {});
    let runtime_error = runtime.error.take();
    let shutdown = runtime.output.shutdown();
    drop(event_loop);
    if let Err(error) = run_result {
        return Err(match shutdown {
            Ok(()) => error.into(),
            Err(cleanup) => {
                std::io::Error::other(format!("{error}; KMS shutdown also failed: {cleanup}"))
                    .into()
            }
        });
    }
    if let Some(error) = runtime_error {
        return Err(match shutdown {
            Ok(()) => error,
            Err(cleanup) => {
                std::io::Error::other(format!("{error}; KMS shutdown also failed: {cleanup}"))
                    .into()
            }
        });
    }
    shutdown?;
    Ok(())
}

struct Runtime<W> {
    core: Core,
    wm: W,
    output: KmsOutput,
    control: WaylandControl,
    windows: HashMap<WlSurface, WindowId>,
    toplevels: HashMap<WindowId, ToplevelSurface>,
    key_forwarding: HashMap<u32, bool>,
    button_forwarding: HashMap<u32, bool>,
    pointer_position: [f64; 2],
    gpu_in_flight: bool,
    poll_timer_scheduled: bool,
    retry_after: Option<Instant>,
    retry_count: u8,
    error: Option<Box<dyn Error>>,
}

impl<W: WindowManager> Runtime<W> {
    fn fail(&mut self, error: Box<dyn Error>, signal: &LoopSignal) {
        self.error = Some(error);
        signal.stop();
        signal.wakeup();
    }

    fn handle_wayland(&mut self, events: Vec<WlEvent>) -> Result<(), Box<dyn Error>> {
        for event in events {
            match event {
                WlEvent::ToplevelCreated(surface) => {
                    let root = surface.wl_surface().clone();
                    let id = self.core.create_window(root.clone())?;
                    self.windows.insert(root, id);
                    self.toplevels.insert(id, surface);
                    self.update_wm(Event::WindowCreated(id))?;
                }
                WlEvent::ToplevelDestroyed(surface) => {
                    if let Some(id) = self.windows.remove(surface.wl_surface()) {
                        self.toplevels.remove(&id);
                        self.core.destroy_window(id);
                        self.update_wm(Event::WindowDestroyed(id))?;
                    }
                }
                WlEvent::SurfaceCommitted(commit) => {
                    let root = commit.surface.clone();
                    let view = self.core.desktop_view();
                    let before = self
                        .windows
                        .get(&root)
                        .and_then(|id| view.window(*id))
                        .is_some_and(|window| window.mapped);
                    self.core.surface_commit(commit)?;
                    if let Some(id) = self.windows.get(&root).copied() {
                        let after = self
                            .core
                            .desktop_view()
                            .window(id)
                            .is_some_and(|window| window.mapped);
                        if before != after {
                            self.update_wm(if after {
                                Event::WindowMapped(id)
                            } else {
                                Event::WindowUnmapped(id)
                            })?;
                        }
                    }
                }
                WlEvent::SurfaceDestroyed(surface) => self.core.surface_destroyed(&surface),
                WlEvent::ConfigureAck(surface, _) => {
                    if let Some(id) = self.windows.get(&surface).copied() {
                        self.update_wm(Event::ConfigureAck(id))?;
                    }
                }
                WlEvent::CursorImageChanged(image) => self.core.set_cursor_image(image),
                WlEvent::PopupDestroyed(_) => self.core.invalidate(),
                WlEvent::MoveRequest(surface, button, pointer) => {
                    if let Some(window) = self.windows.get(surface.wl_surface()).copied() {
                        self.update_wm(Event::WindowMoveRequest {
                            window,
                            button,
                            pointer,
                        })?;
                    }
                }
                WlEvent::ResizeRequest(surface, button, pointer, edge) => {
                    let edges = match edge as u32 {
                        1 => [0, -1],
                        2 => [0, 1],
                        4 => [-1, 0],
                        5 => [-1, -1],
                        6 => [-1, 1],
                        8 => [1, 0],
                        9 => [1, -1],
                        10 => [1, 1],
                        _ => continue,
                    };
                    if let Some(window) = self.windows.get(surface.wl_surface()).copied() {
                        self.update_wm(Event::WindowResizeRequest {
                            window,
                            button,
                            pointer,
                            edges,
                        })?;
                    }
                }
                WlEvent::ToplevelRequest(surface, request) => {
                    let Some(window) = self.windows.get(surface.wl_surface()).copied() else {
                        continue;
                    };
                    let (maximized, fullscreen) = match request {
                        axial_wl::ToplevelRequest::Maximize => (Some(true), None),
                        axial_wl::ToplevelRequest::Unmaximize => (Some(false), None),
                        axial_wl::ToplevelRequest::Fullscreen(_) => (None, Some(true)),
                        axial_wl::ToplevelRequest::Unfullscreen => (None, Some(false)),
                        axial_wl::ToplevelRequest::Minimize => {
                            self.update_wm(Event::WindowMinimizeRequested(window))?;
                            continue;
                        }
                    };
                    self.update_wm(Event::WindowStateRequested {
                        window,
                        maximized,
                        fullscreen,
                    })?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn update_wm(&mut self, event: Event) -> Result<InputDisposition, Box<dyn Error>> {
        let response = self.core.update_wm(&mut self.wm, event);
        for action in response.actions {
            match action {
                Action::Focus(window) => {
                    let surface = window
                        .map(|id| {
                            self.toplevels
                                .get(&id)
                                .map(|surface| surface.wl_surface().clone())
                                .ok_or("focus action references an unknown window")
                        })
                        .transpose()?;
                    self.control.focus(surface);
                }
                Action::Configure(id, request) => {
                    let surface = self
                        .toplevels
                        .get(&id)
                        .ok_or("configure action references an unknown window")?;
                    self.control.configure(
                        surface,
                        request.size,
                        request.maximized,
                        request.fullscreen,
                    )?;
                }
                Action::Close(id) => {
                    let surface = self
                        .toplevels
                        .get(&id)
                        .ok_or("close action references an unknown window")?;
                    self.control.close(surface)?;
                }
                Action::Redraw => {}
            }
        }
        Ok(response.input)
    }

    fn handle_key(
        &mut self,
        event: impl KeyboardKeyEvent<smithay::backend::libinput::LibinputInputBackend>,
    ) -> Result<(), Box<dyn Error>> {
        let key = event.key_code();
        let state = event.state();
        let disposition = self.update_wm(Event::KeyboardKey {
            key: key.raw(),
            pressed: state == smithay::backend::input::KeyState::Pressed,
        })?;
        let grabbed = self.control.keyboard_is_grabbed();
        let forward = match state {
            smithay::backend::input::KeyState::Pressed => *self
                .key_forwarding
                .entry(key.raw())
                .or_insert(disposition == InputDisposition::Forward || grabbed),
            smithay::backend::input::KeyState::Released => {
                self.key_forwarding.remove(&key.raw()).unwrap_or(false)
            }
        };
        self.control
            .keyboard_input(key, state, event.time_msec(), forward)?;
        Ok(())
    }

    fn handle_input(
        &mut self,
        event: InputEvent<smithay::backend::libinput::LibinputInputBackend>,
    ) -> Result<(), Box<dyn Error>> {
        match event {
            InputEvent::Keyboard { event } => self.handle_key(event),
            InputEvent::PointerMotion { event } => {
                let delta = event.delta();
                self.move_pointer(
                    [
                        self.pointer_position[0] + delta.x,
                        self.pointer_position[1] + delta.y,
                    ],
                    event.time_msec(),
                )
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let size = self.core.output_size();
                let position = event.position_transformed(
                    (i32::try_from(size[0])?, i32::try_from(size[1])?).into(),
                );
                self.move_pointer([position.x, position.y], event.time_msec())
            }
            InputEvent::PointerButton { event } => {
                let pressed = event.state() == ButtonState::Pressed;
                self.handle_pointer_button(event.button_code(), pressed, event.time_msec())
            }
            InputEvent::PointerAxis { event } => self.handle_pointer_axis(event),
            _ => Ok(()),
        }
    }

    fn handle_pointer_axis(
        &mut self,
        event: impl PointerAxisEvent<smithay::backend::libinput::LibinputInputBackend>,
    ) -> Result<(), Box<dyn Error>> {
        let source = event.source();
        let time = event.time_msec();
        let mut frame = AxisFrame::new(time).source(source);
        let mut values = [0.0; 2];
        for (axis, index) in [(Axis::Horizontal, 0), (Axis::Vertical, 1)] {
            frame = frame.relative_direction(axis, event.relative_direction(axis));
            if let Some(value) = event.amount(axis) {
                if !value.is_finite() {
                    return Err("input backend produced a nonfinite scroll value".into());
                }
                values[index] = value;
                frame = if source == AxisSource::Finger && value == 0.0 {
                    frame.stop(axis)
                } else {
                    frame.value(axis, value)
                };
            }
            if let Some(value) = event.amount_v120(axis) {
                if !value.is_finite() || value < f64::from(i32::MIN) || value > f64::from(i32::MAX)
                {
                    return Err("input backend produced an invalid discrete scroll value".into());
                }
                frame = frame.v120(axis, value.round() as i32);
            }
        }

        let target = self
            .core
            .hit_test(&self.wm, Instant::now(), self.pointer_position)?;
        let grabbed = self.control.pointer_is_grabbed();
        let disposition = self.update_wm(Event::PointerAxis {
            horizontal: values[0],
            vertical: values[1],
            window: target.as_ref().map(|(window, _, _)| *window),
            grabbed,
        })?;
        if grabbed || (disposition == InputDisposition::Forward && target.is_some()) {
            if !grabbed && disposition == InputDisposition::Forward {
                self.control.pointer_motion(
                    self.pointer_position,
                    target.map(|(_, surface, origin)| (surface, origin)),
                    time,
                )?;
            }
            self.control.pointer_axis(frame)?;
        }
        Ok(())
    }

    fn move_pointer(&mut self, position: [f64; 2], time: u32) -> Result<(), Box<dyn Error>> {
        if position.iter().any(|value| !value.is_finite()) {
            return Err("input backend produced a nonfinite pointer position".into());
        }
        let size = self.core.output_size();
        self.pointer_position = [
            position[0].clamp(0.0, f64::from(size[0])),
            position[1].clamp(0.0, f64::from(size[1])),
        ];
        self.core.set_pointer_position(self.pointer_position);
        let target = self
            .core
            .hit_test(&self.wm, Instant::now(), self.pointer_position)?;
        let grabbed = self.control.pointer_is_grabbed();
        let disposition = self.update_wm(Event::PointerMotion {
            position: self.pointer_position,
            window: target.as_ref().map(|(window, _, _)| *window),
            grabbed,
        })?;
        let target = target.map(|(_, surface, origin)| (surface, origin));
        self.control.pointer_motion(
            self.pointer_position,
            if disposition == InputDisposition::Forward || grabbed {
                target
            } else {
                None
            },
            time,
        )?;
        Ok(())
    }

    fn handle_pointer_button(
        &mut self,
        button: u32,
        pressed: bool,
        time: u32,
    ) -> Result<(), Box<dyn Error>> {
        let target = self
            .core
            .hit_test(&self.wm, Instant::now(), self.pointer_position)?;
        let grabbed = self.control.pointer_is_grabbed();
        let disposition = self.update_wm(Event::PointerButton {
            button,
            pressed,
            window: target.as_ref().map(|(window, _, _)| *window),
            grabbed,
        })?;
        let forward = if pressed {
            if !grabbed && disposition == InputDisposition::Forward {
                self.control.pointer_motion(
                    self.pointer_position,
                    target
                        .as_ref()
                        .map(|(_, surface, origin)| (surface.clone(), *origin)),
                    time,
                )?;
            }
            let forward = grabbed || (disposition == InputDisposition::Forward && target.is_some());
            *self.button_forwarding.entry(button).or_insert(forward)
        } else {
            self.button_forwarding.remove(&button).unwrap_or(false)
        };
        if forward {
            self.control.pointer_button(button, pressed, time)?;
        }
        Ok(())
    }

    fn submit_if_possible(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some(deadline) = self.retry_after {
            if Instant::now() < deadline {
                return Ok(());
            }
            self.retry_after = None;
        }
        let Some(index) = self.output.available_target() else {
            return Ok(());
        };
        let target = match index {
            0 => RenderTargetId::FIRST,
            1 => RenderTargetId::SECOND,
            _ => return Err("KMS returned an invalid target index".into()),
        };
        match self.core.render_if_dirty(&self.wm, Instant::now(), target) {
            Ok(Some(_)) => self.gpu_in_flight = true,
            Ok(None) => {}
            Err(error) => {
                self.retry_count += 1;
                if self.retry_count >= MAX_ATTEMPTS {
                    return Err(error);
                }
                self.retry_after = Some(Instant::now() + RETRY_DELAY);
            }
        }
        Ok(())
    }

    fn poll_gpu(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some(target) = self.core.poll_gpu()? {
            self.gpu_in_flight = false;
            let index = if target == RenderTargetId::FIRST {
                0
            } else {
                1
            };
            if let Err(error) = self.output.present(index) {
                self.core.presentation_failed(target);
                self.retry_count += 1;
                if self.retry_count >= MAX_ATTEMPTS {
                    return Err(error);
                }
                self.retry_after = Some(Instant::now() + RETRY_DELAY);
            } else {
                self.retry_count = 0;
            }
        }
        self.submit_if_possible()
    }

    fn handle_page_flip(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some((index, timestamp)) = self.output.receive_page_flip()? {
            let target = match index {
                0 => RenderTargetId::FIRST,
                1 => RenderTargetId::SECOND,
                _ => return Err("KMS returned an invalid flipped target".into()),
            };
            let callbacks = self.core.presentation_complete(target);
            self.control
                .frame_done(callbacks, timestamp.as_millis() as u32)?;
        }
        Ok(())
    }
}

fn schedule_gpu_poll<W: WindowManager + 'static>(
    handle: &LoopHandle<'_, Runtime<W>>,
    signal: &LoopSignal,
    runtime: &mut Runtime<W>,
) {
    if (!runtime.gpu_in_flight && runtime.retry_after.is_none()) || runtime.poll_timer_scheduled {
        return;
    }
    runtime.poll_timer_scheduled = true;
    let signal = signal.clone();
    let timer_signal = signal.clone();
    if let Err(error) = handle.insert_source(
        Timer::from_duration(Duration::from_millis(2)),
        move |_, _, runtime| {
            if let Err(error) = runtime.poll_gpu() {
                runtime.poll_timer_scheduled = false;
                runtime.fail(error, &timer_signal);
                return TimeoutAction::Drop;
            }
            if runtime.gpu_in_flight {
                TimeoutAction::ToDuration(Duration::from_millis(2))
            } else if let Some(deadline) = runtime.retry_after {
                TimeoutAction::ToDuration(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .max(Duration::from_millis(1)),
                )
            } else {
                runtime.poll_timer_scheduled = false;
                TimeoutAction::Drop
            }
        },
    ) {
        runtime.poll_timer_scheduled = false;
        runtime.fail(error.into(), &signal);
    }
}
