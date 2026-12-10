//! Connects the Wayland server to libseat, libinput and the direct-display backend.

mod drm;
mod input;

use std::{
    error::Error,
    sync::Arc,
    time::{Duration, Instant},
};

use calloop::signals::{Signal, Signals};
use smithay::{
    backend::{
        input::{
            Axis, Event, InputEvent, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
            PointerMotionEvent,
        },
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::UdevBackend,
    },
    input::pointer::AxisFrame,
    reexports::{
        calloop::EventLoop,
        wayland_server::{Display, ListeningSocket},
    },
    wayland::compositor::{SurfaceAttributes, TraversalAction, with_surface_tree_downward},
};

use crate::{
    state::{App, ClientState},
    wm::KeyAction,
};

mod agent;

#[derive(Default)]
struct RunMode<'a> {
    #[cfg(feature = "debug-test")]
    self_test: Option<&'a mut crate::self_test::Session>,
    #[cfg(not(feature = "debug-test"))]
    _marker: std::marker::PhantomData<&'a ()>,
}

struct Compositor {
    display: Display<App>,
    app: App,
    clients: Vec<smithay::reexports::wayland_server::Client>,
    output: drm::DrmOutput,
    agent: agent::AgentServer,
    input: smithay::reexports::input::Libinput,
    session: LibSeatSession,
    pending_vt: Option<i32>,
    overview: bool,
    started: Instant,
    quit: bool,
    failure: Option<Box<dyn Error>>,
}

impl Compositor {
    fn switch_vt(&mut self, vt: i32) -> Result<(), Box<dyn Error>> {
        self.input.suspend();
        self.output.pause()?;
        self.session.change_vt(vt)?;
        Ok(())
    }

    fn session(&mut self, event: SessionEvent) {
        let result = match event {
            SessionEvent::PauseSession => {
                log::info!("VT session paused; releasing input and display");
                self.input.suspend();
                self.output.pause()
            }
            SessionEvent::ActivateSession => {
                log::info!("VT session active; reacquiring display and input");
                self.output.resume().and_then(|_| {
                    self.app.set_output_modes(self.output.outputs());
                    self.input.resume().map_err(|_| {
                        std::io::Error::other("libinput could not resume the seat").into()
                    })
                })
            }
        };
        if let Err(error) = result {
            log::error!("VT session transition failed: {error}");
            self.failure = Some(error);
        }
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    run_inner(RunMode::default())
}

#[cfg(feature = "debug-test")]
pub fn run_self_test(session: &mut crate::self_test::Session) -> Result<(), Box<dyn Error>> {
    run_inner(RunMode {
        self_test: Some(session),
    })
}

#[cfg_attr(not(feature = "debug-test"), allow(unused_mut, unused_variables))]
fn run_inner(mut mode: RunMode<'_>) -> Result<(), Box<dyn Error>> {
    let vt: i32 = std::env::var("XDG_VTNR")?.parse()?;
    if vt < 3 {
        return Err("Axial development sessions are restricted to TTY3 and above".into());
    }
    let grid = std::env::var("AXIAL_GRID").unwrap_or_else(|_| "128x128".into());
    let (width, height) = grid
        .split_once('x')
        .ok_or("AXIAL_GRID must be WIDTHxHEIGHT")?;
    let grid = (width.parse::<i32>()?, height.parse::<i32>()?);
    if grid.0 <= 0 || grid.1 <= 0 {
        return Err("AXIAL_GRID dimensions must be positive".into());
    }
    log::info!(
        "starting on TTY{vt} with {}x{} workspace cells",
        grid.0,
        grid.1
    );

    let (mut session, notifier) = LibSeatSession::new()?;
    let udev = UdevBackend::new(session.seat())?;
    let paths = udev
        .device_list()
        .map(|(_, path)| path.to_owned())
        .collect::<Vec<_>>();
    log::info!("found {} DRM device(s)", paths.len());
    #[cfg(feature = "debug-test")]
    #[allow(unused_mut)]
    let mut output = if mode.self_test.is_some() {
        let validation_messages = mode
            .self_test
            .as_deref()
            .expect("self-test mode was checked")
            .validation_messages();
        drm::DrmOutput::new_for_self_test(&mut session, &paths, validation_messages)?
    } else {
        drm::DrmOutput::new(&mut session, &paths)?
    };
    #[cfg(not(feature = "debug-test"))]
    let output = drm::DrmOutput::new(&mut session, &paths)?;
    #[cfg(feature = "debug-test")]
    if let Some(test) = mode.self_test.as_deref_mut() {
        test.set_synchronization_validation_enabled();
        record_validation_messages(&mut output, test);
    }
    for info in output.outputs() {
        let (width, height) = info.logical_size();
        log::info!(
            "output {} ready: {}x{} at {} mHz",
            info.name,
            width,
            height,
            info.refresh
        );
    }

    let input = input::create(session.clone())?;
    let input_backend = input::backend(input.clone());
    let display = Display::<App>::new()?;
    #[allow(unused_mut)]
    let mut app = App::new(&display.handle(), output.outputs(), grid);
    #[cfg(feature = "debug-test")]
    if mode.self_test.is_some() {
        app.wm.debug_output = true;
    }
    let socket =
        std::env::var("AXIAL_WAYLAND_DISPLAY").unwrap_or_else(|_| format!("wayland-axial-{vt}"));
    let listener = ListeningSocket::bind(&socket)?;
    log::info!("Wayland socket listening: {socket}");
    let agent_socket = agent::socket_path(vt)?;
    let agent = agent::AgentServer::bind(&agent_socket)?;
    log::info!("agent control socket listening: {}", agent_socket.display());
    let mut compositor = Compositor {
        display,
        app,
        clients: Vec::new(),
        output,
        agent,
        input,
        session,
        pending_vt: None,
        overview: false,
        started: Instant::now(),
        quit: false,
        failure: None,
    };

    let mut event_loop: EventLoop<'static, Compositor> = EventLoop::try_new()?;
    event_loop
        .handle()
        .insert_source(notifier, |event, _, state| state.session(event))?;
    event_loop
        .handle()
        .insert_source(input_backend, |event, _, state| {
            if let InputEvent::Keyboard { event } = &event {
                match state
                    .app
                    .key(event.key_code(), event.state(), event.time_msec())
                {
                    KeyAction::SwitchVt(vt) => state.pending_vt = Some(vt),
                    KeyAction::Quit => state.quit = true,
                    _ => {}
                }
            }
            match event {
                InputEvent::PointerMotion { event } => {
                    state
                        .app
                        .motion(event.delta_x(), event.delta_y(), event.time_msec())
                }
                InputEvent::PointerButton { event } => {
                    state
                        .app
                        .button(event.button_code(), event.state(), event.time_msec())
                }
                InputEvent::PointerAxis { event } => {
                    let mut frame = AxisFrame::new(event.time_msec()).source(event.source());
                    for axis in [Axis::Horizontal, Axis::Vertical] {
                        if let Some(value) = event.amount(axis) {
                            frame = frame.value(axis, value);
                        }
                        if let Some(value) = event.amount_v120(axis) {
                            frame = frame.v120(axis, value as i32);
                        }
                    }
                    let steps = event
                        .amount_v120(Axis::Vertical)
                        .map(|value| value / 120.0)
                        .unwrap_or_else(|| event.amount(Axis::Vertical).unwrap_or(0.0) / 40.0);
                    state.app.axis(frame, steps);
                }
                _ => {}
            }
        })?;
    event_loop.handle().insert_source(
        Signals::new(&[Signal::SIGINT, Signal::SIGTERM])?,
        |_, _, state| {
            log::info!("termination signal received");
            state.quit = true;
        },
    )?;

    log::info!("compositor event loop running on {socket}");
    #[cfg(feature = "debug-test")]
    let self_test_deadline = mode.self_test.as_deref_mut().map(|test| {
        test.begin();
        Instant::now() + test.duration()
    });
    while !compositor.quit {
        #[cfg(feature = "debug-test")]
        if let Some(deadline) = self_test_deadline {
            if Instant::now() >= deadline {
                break;
            }
            if mode
                .self_test
                .as_deref()
                .is_some_and(crate::self_test::Session::continuous)
            {
                compositor.app.dirty = true;
            }
        }
        let timeout = if compositor.output.is_active() && compositor.app.dirty {
            Duration::ZERO
        } else if compositor.agent.has_clients() {
            Duration::from_millis(10)
        } else if compositor.app.wm.home {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(100)
        };
        event_loop.dispatch(timeout, &mut compositor)?;
        while let Some(stream) = listener.accept()? {
            let client = compositor
                .display
                .handle()
                .insert_client(stream, Arc::new(ClientState::default()))?;
            compositor.clients.push(client);
            log::info!(
                "Wayland client connected ({} total)",
                compositor.clients.len()
            );
        }
        compositor.display.dispatch_clients(&mut compositor.app)?;
        compositor.display.flush_clients()?;
        compositor.agent.poll(
            &mut compositor.app,
            &compositor.display.handle(),
            compositor.started.elapsed().as_millis() as u32,
        )?;
        compositor.display.flush_clients()?;
        if let Some(vt) = compositor.pending_vt.take() {
            log::info!("switching to TTY{vt}");
            if let Err(error) = compositor.switch_vt(vt) {
                compositor.failure = Some(error);
            }
        }
        if let Some(error) = compositor.failure.take() {
            #[cfg(feature = "debug-test")]
            if let Some(test) = mode.self_test.as_deref_mut() {
                record_validation_messages(&mut compositor.output, test);
            }
            return Err(error);
        }

        let overview = compositor.app.wm.overview();
        if overview != compositor.overview {
            compositor.overview = overview;
            compositor.app.dirty = true;
        }
        if compositor.output.is_active() && compositor.app.dirty {
            #[cfg(feature = "debug-test")]
            if let Some(test) = mode.self_test.as_deref_mut() {
                let draw_result = compositor.output.draw_self_test(&compositor.app.wm);
                record_validation_messages(&mut compositor.output, test);
                let captures = draw_result?;
                test.record_captures(captures);
            } else {
                compositor.output.draw(&compositor.app.wm)?;
            }
            #[cfg(not(feature = "debug-test"))]
            compositor.output.draw(&compositor.app.wm)?;
            let time = compositor.started.elapsed().as_millis() as u32;
            for window in &compositor.app.wm.windows {
                send_frame_callbacks(window.surface.wl_surface(), time);
            }
            compositor.app.dirty = false;
        }
        #[cfg(feature = "debug-test")]
        if let Some(test) = mode.self_test.as_deref_mut() {
            record_validation_messages(&mut compositor.output, test);
        }
    }
    #[cfg(feature = "debug-test")]
    if let Some(test) = mode.self_test.as_deref_mut() {
        record_validation_messages(&mut compositor.output, test);
    }
    Ok(())
}

#[cfg(feature = "debug-test")]
fn record_validation_messages(output: &mut drm::DrmOutput, test: &mut crate::self_test::Session) {
    for (severity, message) in output.take_validation_messages() {
        test.record_validation_message(severity, message);
    }
}

fn send_frame_callbacks(
    surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    time: u32,
) {
    with_surface_tree_downward(
        surface,
        (),
        |_, _, &()| TraversalAction::DoChildren(()),
        |_, states, &()| {
            for callback in states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .drain(..)
            {
                callback.done(time);
            }
        },
        |_, _, &()| true,
    );
}
