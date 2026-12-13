use std::{
    ffi::OsString,
    time::{Duration, Instant},
};

use axial_renderer::{Renderer, is_device_lost};
use axial_wl::{KmsDevice, KmsOutput, ToplevelRequest, WaylandControl, WlEvent};
use calloop::{
    EventLoop, Interest, Mode, PostAction,
    generic::Generic,
    signals::{Signal, Signals},
};
use nix::{errno::Errno, sys::signal::SigSet};
use smithay::{
    backend::{
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{UdevBackend, UdevEvent},
    },
    reexports::wayland_server::{ListeningSocket, Resource},
};

use crate::{
    Action, Event, InputDisposition, KeyboardConfig, Result, WindowId, WindowManager,
    desktop::Desktop,
    input::Input,
    output::{TARGETS, allocate},
};

mod clients;
#[cfg(test)]
mod tests;

use clients::Clients;

const GPU_POLL: Duration = Duration::from_millis(2);
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_millis(16);
const MAX_ATTEMPTS: u8 = 3;

#[derive(Default)]
pub struct Options {
    pub output: Option<String>,
    pub hz: Option<u32>,
    pub duration: Option<Duration>,
    pub command: Vec<OsString>,
    pub keyboard: KeyboardConfig,
    pub im_module: Option<OsString>,
}

pub fn run<W: WindowManager + 'static>(wm: W, options: Options) -> Result<()> {
    // Block before Vulkan creates threads, and restore the caller's mask in the client.
    let mask = SigSet::thread_get_mask()?;
    let signals = Signals::new(&[
        Signal::SIGINT,
        Signal::SIGTERM,
        Signal::SIGHUP,
        Signal::SIGCHLD,
    ])?;
    let mut event_loop = EventLoop::<Runtime<W>>::try_new()?;
    let handle = event_loop.handle();
    let (session, notifier) = LibSeatSession::new()?;
    handle.insert_source(notifier, |event, _, rt| {
        if matches!(event, SessionEvent::PauseSession) {
            rt.stop = true;
        }
    })?;
    let udev = UdevBackend::new(session.seat())?;
    let device = KmsDevice::open(&session, &udev, options.output.as_deref(), options.hz)?;
    let (renderer, targets) = allocate(device.info())?;
    let mode = device.info().mode;
    let size = [mode.width, mode.height];
    let control = WaylandControl::new(mode, &options.keyboard)?;
    let input = Input::new(
        options.keyboard.repeat_delay_ms,
        options.keyboard.repeat_rate,
    );
    let clients = ListeningSocket::bind_auto("wayland", 1..33)?;
    let socket = clients.socket_name().unwrap().to_owned();
    let profiles = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|p| p.join(".local/share")))
        .ok_or("cannot locate the user data directory")?
        .join("axial/profiles");
    let mut rt = Runtime::new(
        wm,
        renderer,
        size,
        control,
        input,
        Clients::new(socket, mask, options.im_module, profiles),
    )?;
    let mut output = device.bind(targets)?;

    rt.register_wayland(&event_loop, clients)?;
    handle.insert_source(axial_wl::input_backend(&session)?, |event, _, rt| {
        rt.process(|rt| rt.input_event(event));
    })?;
    handle.insert_source(udev, |event, _, rt| rt.devices.push(event))?;
    let drm_token = handle.insert_source(
        Generic::new(output.event_fd()?, Interest::READ, Mode::Level),
        |_, _, rt| {
            rt.drm_ready = true;
            Ok(PostAction::Continue)
        },
    )?;

    eprintln!(
        "Axial listening on {}. Ctrl+Alt+Esc to exit.",
        rt.clients.display.to_string_lossy()
    );
    if let Err(error) = rt.clients.connect_input_method(&mut rt.control) {
        eprintln!("axial: cannot connect Fcitx5: {error}");
    }
    if !options.command.is_empty() {
        rt.clients.startup = Some(rt.clients.launch(&options.command)?);
    }
    handle.insert_source(signals, |event, _, rt| {
        if event.signal() == Signal::SIGCHLD {
            rt.process(|rt| {
                rt.stop |= rt.clients.reap()?;
                Ok(())
            });
        } else {
            rt.stop = true;
        }
    })?;

    let result = rt.drive(&mut event_loop, &mut output, options.duration);
    // Close the duplicated poll fd before returning the original fd to libseat.
    // Keep the session notifier alive until the DRM device has been returned.
    handle.remove(drm_token);
    let shutdown = output.shutdown();
    match (result, shutdown) {
        (Err(e), Err(cleanup)) => Err(format!("{e}, KMS shutdown also failed: {cleanup}").into()),
        (run, close) => run.and(close),
    }
}

pub(super) struct Runtime<W> {
    pub wm: W,
    pub desktop: Desktop,
    pub control: WaylandControl,
    pub input: Input,
    clients: Clients,
    renderer: Renderer,
    pub stop: bool,
    error: Option<Box<dyn std::error::Error>>,
    drm_ready: bool,
    devices: Vec<UdevEvent>,
}

impl<W: WindowManager> Runtime<W> {
    fn new(
        wm: W,
        mut renderer: Renderer,
        size: [u32; 2],
        control: WaylandControl,
        input: Input,
        clients: Clients,
    ) -> Result<Self> {
        for &source in wm.shaders() {
            renderer.register_shader(source)?;
        }
        Ok(Self {
            wm,
            desktop: Desktop::new(size, &renderer)?,
            control,
            input,
            clients,
            renderer,
            stop: false,
            error: None,
            drm_ready: false,
            devices: Vec::new(),
        })
    }

    fn register_wayland(
        &self,
        event_loop: &EventLoop<'_, Self>,
        clients: ListeningSocket,
    ) -> Result<()> {
        let handle = event_loop.handle();
        let display = Generic::new(self.control.event_fd()?, Interest::READ, Mode::Level);
        handle.insert_source(display, |_, _, rt| {
            rt.process(|rt| {
                rt.control.dispatch();
                rt.drain_wayland()
            });
            Ok(PostAction::Continue)
        })?;
        handle.insert_source(
            Generic::new(clients, Interest::READ, Mode::Level),
            |_, socket, rt| {
                rt.process(|rt| Ok(rt.control.accept(socket)?));
                Ok(PostAction::Continue)
            },
        )?;
        Ok(())
    }

    fn process(&mut self, action: impl FnOnce(&mut Self) -> Result<()>) {
        if !self.stop && self.error.is_none() {
            self.error = action(self).err();
        }
    }

    fn drive(
        &mut self,
        event_loop: &mut EventLoop<'_, Self>,
        output: &mut KmsOutput,
        duration: Option<Duration>,
    ) -> Result<()> {
        let start = Instant::now();
        let end = duration
            .map(|d| start.checked_add(d).ok_or("duration is too long"))
            .transpose()?;
        let mut deadline = None;
        let mut retry = Retry::default();
        let mut timeout = Some(Duration::ZERO);
        loop {
            event_loop.dispatch(timeout, self)?;
            if let Some(error) = self.error.take() {
                return Err(error);
            }
            self.repeat_key(Instant::now())?;
            if !output.is_active() {
                return Ok(());
            }
            for event in self.devices.drain(..) {
                output.check_device(event)?;
            }
            self.drain_wayland()?;
            let now = Instant::now();
            self.stop |= end.is_some_and(|until| now >= until);

            if std::mem::take(&mut self.drm_ready)
                && let Some(timestamp) = output.receive_page_flip()?
            {
                self.control
                    .finish_frame(Some(timestamp.as_millis() as u32));
                deadline = None;
                retry = Retry::default();
            }
            if self.stop && output.available_target().is_some() {
                return Ok(());
            }
            if self.renderer.in_flight().is_some()
                && let Some(id) = self.renderer.poll_completion()?
            {
                let index = usize::from(id == TARGETS[1]);
                match output.present(index) {
                    Ok(()) => deadline = Some(now + FRAME_TIMEOUT),
                    Err(error) => {
                        self.control.finish_frame(None);
                        self.desktop.dirty = true;
                        deadline = None;
                        if !matches!(error.raw_os_error(), Some(code) if code == Errno::EBUSY as i32 || code == Errno::EAGAIN as i32)
                        {
                            return Err(format!("atomic KMS commit failed: {error}").into());
                        }
                        retry.failed(error.into())?;
                    }
                }
            }
            if deadline.is_some_and(|at| now >= at) {
                let stage = if self.renderer.in_flight().is_some() {
                    "GPU completion"
                } else {
                    "KMS page flip"
                };
                return Err(format!("{stage} timed out, refusing to reuse the target").into());
            }

            // The one submission point. No input/DRM callback may render halfway
            // through a batch of related commits or WM operations.
            if !self.stop
                && self.renderer.in_flight().is_none()
                && let Some(index) = output.available_target()
                && retry.ready(now)
                && (self.desktop.dirty || self.control.has_callbacks())
            {
                let layout = self.wm.layout(&self.desktop.view(&self.control), now);
                self.refresh_pointer(&layout)?;
                self.drain_wayland()?;
                let list = self.desktop.draw(&layout)?;
                match self.renderer.render(
                    TARGETS[index],
                    &list.items,
                    start.elapsed().as_secs_f32(),
                ) {
                    Ok(()) => {
                        self.control.begin_frame(list.visible);
                        self.desktop.dirty = layout.next_frame;
                        deadline = Some(Instant::now() + FRAME_TIMEOUT);
                    }
                    Err(e) if is_device_lost(e.as_ref()) => return Err(e),
                    Err(e) => {
                        self.desktop.dirty = true;
                        retry.failed(e)?;
                    }
                }
            }
            self.control.flush()?;
            let now = Instant::now();
            let poll = self.renderer.in_flight().map(|_| now + GPU_POLL);
            let end = end.filter(|_| !self.stop);
            timeout = [deadline, poll, retry.after, end, self.input.repeat_at()]
                .into_iter()
                .flatten()
                .min()
                .map(|at| at.saturating_duration_since(now));
        }
    }

    pub fn drain_wayland(&mut self) -> Result<()> {
        let mut updates = Vec::new();
        // Rejecting an upload can enqueue the client's destruction events.
        // Apply those before passing any of this batch to the WM.
        while let Some(event) = self.control.next_event() {
            let id = |surface: &_| self.desktop.id(surface);
            let update = match event {
                WlEvent::ToplevelCreated(top) if top.wl_surface().is_alive() => {
                    Some(Event::WindowCreated(self.desktop.create(top)?))
                }
                WlEvent::ToplevelCreated(_) => None,
                WlEvent::ToplevelDestroyed(top) => {
                    let Some(window) = id(top.wl_surface()) else {
                        continue;
                    };
                    self.desktop.windows.remove(&window);
                    self.desktop.dirty = true;
                    Some(Event::WindowDestroyed(window))
                }
                WlEvent::SurfaceCommitted(commit) => {
                    self.desktop
                        .commit(&self.renderer, &mut self.control, commit)?
                }
                WlEvent::SurfaceDestroyed(surface) => {
                    self.desktop.destroy_surface(&surface);
                    None
                }
                WlEvent::ConfigureAck(surface) => id(&surface).map(Event::ConfigureAck),
                WlEvent::CursorImageChanged(image) => {
                    self.desktop.cursor = image;
                    self.desktop.dirty = true;
                    None
                }
                WlEvent::TreeChanged => {
                    self.desktop.dirty = true;
                    None
                }
                WlEvent::MoveRequest(top, button, pointer) => {
                    id(top.wl_surface()).map(|window| Event::WindowMoveRequest {
                        window,
                        button,
                        pointer,
                    })
                }
                WlEvent::ResizeRequest(top, button, pointer, edge) => {
                    let Some(window) = id(top.wl_surface()) else {
                        continue;
                    };
                    let edge = edge as i8;
                    let edges = [
                        ((edge >> 3) & 1) - ((edge >> 2) & 1),
                        ((edge >> 1) & 1) - (edge & 1),
                    ];
                    Some(Event::WindowResizeRequest {
                        window,
                        button,
                        pointer,
                        edges,
                    })
                }
                WlEvent::ToplevelRequest(top, request) => {
                    let Some(window) = id(top.wl_surface()) else {
                        continue;
                    };
                    Some(match request {
                        ToplevelRequest::Minimize => Event::WindowMinimizeRequested(window),
                        ToplevelRequest::Maximize | ToplevelRequest::Unmaximize => {
                            Event::WindowStateRequested {
                                window,
                                maximized: Some(matches!(request, ToplevelRequest::Maximize)),
                                fullscreen: None,
                            }
                        }
                        ToplevelRequest::Fullscreen(_) | ToplevelRequest::Unfullscreen => {
                            Event::WindowStateRequested {
                                window,
                                maximized: None,
                                fullscreen: Some(matches!(request, ToplevelRequest::Fullscreen(_))),
                            }
                        }
                    })
                }
            };
            if let Some(update) = update {
                updates.push(update);
            }
        }
        // The view passed to WM includes every applied member of a synchronized tree.
        for event in updates {
            if self.current(event) {
                self.update(event)?;
            }
        }
        Ok(())
    }

    fn current(&self, event: Event) -> bool {
        match event {
            Event::WindowCreated(w)
            | Event::ConfigureAck(w)
            | Event::WindowMinimizeRequested(w)
            | Event::WindowStateRequested { window: w, .. }
            | Event::WindowMoveRequest { window: w, .. }
            | Event::WindowResizeRequest { window: w, .. } => self.desktop.windows.contains_key(&w),
            Event::WindowMapped(w) => self
                .desktop
                .view(&self.control)
                .window(w)
                .is_some_and(|v| v.mapped),
            Event::WindowUnmapped(w) => self
                .desktop
                .view(&self.control)
                .window(w)
                .is_some_and(|v| !v.mapped),
            _ => true,
        }
    }

    pub fn update(&mut self, event: Event) -> Result<InputDisposition> {
        let response = self.wm.update(&self.desktop.view(&self.control), event);
        for action in response.actions {
            match action {
                Action::Launch(argv) => {
                    if let Err(error) = self.clients.launch(&argv) {
                        eprintln!("axial: {error}");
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
                Action::Close(id) => self.control.close(self.desktop.toplevel(id)?),
                Action::Redraw => self.desktop.dirty = true,
            }
        }
        Ok(response.input)
    }

    fn focus(&mut self, id: Option<WindowId>) -> Result<()> {
        if self.control.keyboard_is_grabbed() {
            return Ok(());
        }
        let next = id.map(|id| self.desktop.toplevel(id)).transpose()?;
        if next.is_some_and(|top| !self.desktop.surfaces.contains_key(top.wl_surface())) {
            return Err("WM tried to focus an unmapped window".into());
        }
        let old = self.control.keyboard_focus();
        if old.as_ref() == next.map(|t| t.wl_surface()) {
            return Ok(());
        }
        if let Some(id) = old.as_ref().and_then(|root| self.desktop.id(root)) {
            self.control.activate(self.desktop.toplevel(id)?, false);
        }
        if let Some(top) = next {
            self.control.activate(top, true);
        }
        self.control.focus(next.map(|top| top.wl_surface().clone()));
        Ok(())
    }
}

#[derive(Default)]
struct Retry {
    attempts: u8,
    after: Option<Instant>,
}

impl Retry {
    fn failed(&mut self, error: Box<dyn std::error::Error>) -> Result<()> {
        self.attempts += 1;
        if self.attempts >= MAX_ATTEMPTS {
            return Err(error);
        }
        eprintln!("Frame attempt {} failed: {error}, retrying", self.attempts);
        self.after = Some(Instant::now() + RETRY_DELAY);
        Ok(())
    }

    fn ready(&mut self, now: Instant) -> bool {
        if self.after.is_some_and(|at| now < at) {
            return false;
        }
        self.after = None;
        true
    }
}
