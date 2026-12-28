use crate::desktop::{Damage, ViewportIcon};
use crate::stats::{Trace, Wake};
use std::{
    collections::HashMap,
    ffi::OsString,
    time::{Duration, Instant},
};

use axial_renderer::{
    CompletedFrame, Readback, RenderTargetId, Renderer, Rotation, SubmissionTime, is_device_lost,
};
use axial_wl::{
    CaptureSource, KmsOutput, OutputMode, Toplevel, ToplevelRequest, WaylandControl, WlEvent,
};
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
    reexports::wayland_server::{
        ListeningSocket, Resource, backend::ObjectId, protocol::wl_surface::WlSurface,
    },
};

use crate::{
    Action, Event, InputDisposition, KeyboardConfig, OutputTransform, Result, WindowId,
    WindowManager, WmResponse,
    desktop::Desktop,
    input::Input,
    output::{self, TARGETS},
};

mod appearance;
pub use appearance::Appearance;
mod clients;
mod close;
pub(crate) use close::CloseHold;
mod control;
mod demand;
use demand::Next;
mod management;
mod notifications;
mod schedule;
#[cfg(test)]
mod tests;

use clients::Clients;

const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_millis(16);
const MAX_ATTEMPTS: u8 = 3;

enum Front {
    Debug(RenderTargetId),
    Reuse(RenderTargetId),
}

#[derive(Default)]
pub struct Options {
    pub rotations: std::collections::BTreeMap<String, OutputTransform>,
    pub subpixel: std::collections::BTreeMap<String, crate::Subpixel>,
    pub output: Option<crate::OutputConfig>,
    pub secondary: Vec<crate::OutputConfig>,
    pub configured_outputs: bool,
    pub hz: Option<u32>,
    pub duration: Option<Duration>,
    pub command: Vec<OsString>,
    pub shell: Vec<OsString>,
    pub shell_helpers: Vec<std::fs::Metadata>,
    pub clipboard_helpers: Vec<std::fs::Metadata>,
    pub single_seat_apps: Vec<std::fs::Metadata>,
    pub headless: Option<[u32; 2]>,
    pub gpu: Option<std::path::PathBuf>,
    pub preallocated_seats: usize,
    pub client_sync: std::collections::BTreeMap<String, axial_config::ClientSync>,
    pub frame_margin: Duration,
    pub thumbnail_fps: Option<u8>,
    pub agents: Vec<String>,
    pub stats: bool,
    pub stats_csv: Option<std::path::PathBuf>,
    pub capture: bool,
    pub mcp: bool,
    pub xwayland: bool,
    pub rd_server: Option<std::net::IpAddr>,
    pub screencopy: bool,
    pub decorations: crate::Decorations,
    pub physical_seats: Vec<crate::PhysicalSeat>,
    pub keyboard: KeyboardConfig,
    pub im_module: Option<OsString>,
}

impl Options {
    pub fn auto_outputs(&self) -> bool {
        self.output.is_none() && self.secondary.is_empty() && self.hz.is_none()
    }
}

fn scanout_rotation(transform: OutputTransform) -> Rotation {
    match transform {
        OutputTransform::Normal => Rotation::Normal,
        OutputTransform::_90 => Rotation::Clockwise,
        OutputTransform::_180 => Rotation::Half,
        OutputTransform::_270 => Rotation::Counterclockwise,
        _ => unreachable!("output management only accepts quarter turns"),
    }
}

struct Offscreen {
    publication: Option<u64>,
    window: Option<Box<axial_renderer::Composition>>,
    size: [u32; 2],
    target: RenderTargetId,
}

// One render is outstanding per device. Only a successful commit transfers
// the lock acknowledgement and readback to the output's pending flip.
struct Submission {
    started: Instant,
    deadline: Instant,
    source: CaptureSource,
    lock: Option<ObjectId>,
    measure: Option<(usize, Duration, Duration, Damage)>,
}

struct Flip {
    // Disconnect cancels the timeout, not KMS ownership.
    deadline: Option<Instant>,
    timing: Option<SubmissionTime>,
    lock: Option<ObjectId>,
    readback: Option<Readback>,
}

struct Screen {
    clock: schedule::FrameClock,
    mode: OutputMode,
    targets: [RenderTargetId; 2],
    flip: Option<Flip>,
    dirty: bool,
    retry: Retry,
}

impl Screen {
    fn can_read(&self) -> bool {
        self.flip
            .as_ref()
            .is_none_or(|flip| flip.readback.is_none())
    }

    fn new(mode: OutputMode, targets: [RenderTargetId; 2]) -> Self {
        Self {
            mode,
            targets,
            clock: schedule::FrameClock::new(mode.refresh_millihz),
            flip: None,
            dirty: true,
            retry: Retry::default(),
        }
    }
}

pub struct LiveSettings<'a> {
    control: &'a mut WaylandControl,
    renderer: &'a mut Renderer,
    inputs: &'a mut [Input],
    controls: &'a control::Controls,
    seats: &'a mut Option<Vec<(usize, crate::PhysicalSeat)>>,
}

impl LiveSettings<'_> {
    pub fn plan_physical_seats(&mut self, seats: &[crate::PhysicalSeat]) -> Result<bool> {
        *self.seats = self.controls.physical_plan(seats)?;
        Ok(self.seats.is_some())
    }

    pub fn install(
        &mut self,
        old: &KeyboardConfig,
        next: &KeyboardConfig,
        shaders: Option<&[crate::ShaderSource]>,
    ) -> Result<()> {
        let pending = shaders
            .map(|s| self.renderer.prepare_shaders(s))
            .transpose()?;
        if old != next {
            self.control.update_keyboards(old, next)?;
            for input in &mut *self.inputs {
                input.set_repeat(next.repeat_delay_ms, next.repeat_rate);
            }
        }
        if let Some(pending) = pending {
            pending.install();
        }
        Ok(())
    }
}

pub struct Reload {
    pub outputs: Vec<crate::OutputConfig>,
    pub single_seat_apps: Vec<std::fs::Metadata>,
    pub mcp: bool,
    pub rd_server: Option<std::net::IpAddr>,
    pub restart: Vec<&'static str>,
    pub client_sync: std::collections::BTreeMap<String, axial_config::ClientSync>,
    pub frame_margin: Duration,
    pub thumbnail_fps: Option<u8>,
    pub changed: Vec<&'static str>,
    pub warning: Option<String>,
}

pub fn run<W: WindowManager + 'static>(
    wm: W,
    options: Options,
    config_path: Option<&std::path::Path>,
    reload: impl FnMut(&mut W, &mut LiveSettings) -> Result<Reload>,
) -> Result<()> {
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
    let mut screens = Vec::new();
    let mut additional = Vec::new();
    let mut origin = [0; 2];
    let auto_outputs = options.auto_outputs();
    let (primary, mode, mut renderer, mut output) = if let Some([width, height]) = options.headless
    {
        if !options.secondary.is_empty() || options.output.is_some() || width == 0 || height == 0 {
            return Err(
                "--headless needs positive dimensions and excludes physical outputs".into(),
            );
        }
        let hz = options.hz.unwrap_or(60);
        if !(1..=1000).contains(&hz) {
            return Err("headless refresh must be 1..=1000 Hz".into());
        }
        let mode = OutputMode::new(width, height, hz * 1000);
        screens.push(Screen::new(mode, TARGETS));
        (
            "Axial-1".to_owned(),
            mode,
            Renderer::new(width, height, options.gpu.as_deref())?,
            None,
        )
    } else {
        let gpus = output::display_gpus(options.gpu.as_deref())?;
        let (session, notifier) = LibSeatSession::new()?;
        let udev = UdevBackend::new(session.seat())?;
        let (renderer, kms, mut displays) = output::open(&gpus, &session, &udev, &options)?;
        let output::Display {
            name: primary,
            mode,
            targets,
            origin: start,
        } = displays.remove(0);
        origin = start.unwrap_or_default();
        additional = displays;
        screens.push(Screen::new(mode, targets));
        let backend = axial_wl::input_backend(&session)?;
        let mut input = backend.context().clone();
        handle.insert_source(notifier, move |event, _, rt| {
            rt.wake |= Wake::SYSTEM;
            rt.process(|rt| match event {
                SessionEvent::PauseSession => {
                    rt.pending_vt = None;
                    input.suspend();
                    rt.routes.clear();
                    for &index in rt.physical_seats.clone().iter() {
                        rt.reset_input(index)?;
                    }
                    Ok(())
                }
                SessionEvent::ActivateSession => {
                    input.resume().map_err(|_| "cannot resume libinput")?;
                    rt.resumed = true;
                    Ok(())
                }
            });
        })?;
        handle.insert_source(backend, move |event, _, rt| {
            rt.wake |= Wake::INPUT;
            if session.is_active() {
                rt.process(|rt| rt.physical_event(event));
            }
        })?;
        handle.insert_source(udev, |event, _, rt| {
            rt.wake |= Wake::SYSTEM;
            rt.devices.push(event)
        })?;
        (primary, mode, renderer, Some(kms))
    };
    let (ping, source) = calloop::ping::make_ping()?;
    handle.insert_source(source, |(), _, rt| rt.wake |= Wake::GPU)?;
    renderer.notify_completion(move || ping.ping())?;
    let mut control = WaylandControl::new(
        &primary,
        mode,
        &options.keyboard,
        options.decorations,
        &options.physical_seats[0].name,
    )?;
    let size = if output.is_some() {
        let state = dirs::state_dir().ok_or("no state directory for physical output positions")?;
        let defaults = options
            .rotations
            .into_iter()
            .map(|(name, transform)| (format!("{name}-Viewport"), transform))
            .collect();
        control.enable_output_management(state.join("axial/outputs.json"), defaults);
        renderer.orient_scanout(
            screens[0].targets,
            scanout_rotation(control.output_transform(0)),
        )
    } else {
        [mode.width, mode.height]
    };
    if std::path::Path::new(Clients::BELL_PLAYER).is_file() {
        control.enable_system_bell();
    }
    if renderer.supports_backdrop() {
        control.enable_background_effect();
    }
    if options.screencopy || options.capture {
        control.enable_screencopy(
            options.screencopy,
            renderer.capture_modifiers(),
            renderer.dmabuf_device(),
        );
    }
    let input = Input::new(
        options.keyboard.repeat_delay_ms,
        options.keyboard.repeat_rate,
    );
    let clients = ListeningSocket::bind_auto("wayland", 1..33)?;
    let socket = clients
        .socket_name()
        .expect("Wayland listening socket must have a display name")
        .to_owned();
    if options.stats || options.stats_csv.is_some() {
        renderer.enable_timing()?;
    }
    let mut rt = Runtime::new(
        wm,
        renderer,
        axial_management::Rect::new(origin, size).ok_or("primary viewport outside World")?,
        if output.is_some() {
            ViewportIcon::Physical
        } else {
            ViewportIcon::Virtual
        },
        control,
        input,
        Clients::new(socket, mask, options.im_module),
    )?;
    rt.clients.clipboard_helpers = options.clipboard_helpers;
    rt.clients.single_seat_apps = options.single_seat_apps;
    if let Some(path) = options.stats_csv {
        rt.stats_csv = Some(Trace::create(&path)?);
    }
    rt.auto_outputs = auto_outputs;
    for display in additional {
        rt.add_screen(&mut screens, display)?;
    }
    rt.desktop.thumbnail_fps = options.thumbnail_fps;
    rt.client_sync = options.client_sync;
    rt.configured_outputs = options.configured_outputs;
    for (screen, config) in screens
        .iter_mut()
        .zip(options.output.iter().chain(&options.secondary))
    {
        screen.clock.configure(config);
    }
    rt.register_wayland(&event_loop, clients)?;

    rt.register_physical(&options.physical_seats, &options.keyboard)?;
    rt.controls.set_mcp(options.mcp);
    rt.register_controls(
        &event_loop,
        &options.keyboard,
        &options.agents,
        options.preallocated_seats,
        options.capture,
        output.is_none(),
    )?;
    if options.xwayland {
        match rt.control.start_xwayland() {
            Ok((display, fd)) => {
                eprintln!("Axial X11 display {display}");
                rt.clients.x11 = Some(display);
                handle.insert_source(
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
            Err(e) => rt.notifications.show("X11 disabled", e.to_string()),
        }
    }
    let mut drm_tokens = Vec::new();
    if let Some(kms) = &output {
        for (card, fd) in kms.event_fds().enumerate() {
            drm_tokens.push(handle.insert_source(
                Generic::new(fd?, Interest::READ, Mode::Level),
                move |_, _, rt| {
                    rt.drm_ready.push(card);
                    rt.wake |= Wake::DRM;
                    Ok(PostAction::Continue)
                },
            )?);
        }
    }

    eprintln!(
        "Axial listening on {}. Ctrl+Alt+Esc to exit.",
        rt.clients.display.to_string_lossy()
    );
    // run.sh starts a private bus before bind_auto chooses the Wayland socket.
    // Publish it before the shell or IME can activate the portal backend.
    if std::env::var_os("AXIAL_PRIVATE_BUS").is_some() {
        let mut update = std::process::Command::new("dbus-update-activation-environment");
        rt.clients.session_environment(&mut update);
        let names: Vec<_> = update.get_envs().map(|(key, _)| key.to_owned()).collect();
        update.args(names);
        let status = update.status()?;
        if !status.success() {
            return Err(
                format!("updating D-Bus activation environment failed with {status}").into(),
            );
        }
    }
    rt.connect_input_methods();
    rt.clients.set_rd(options.rd_server, &mut rt.notifications);
    if !options.shell.is_empty() {
        rt.clients
            .start_shell(&options.shell, options.shell_helpers)?;
    }
    if !options.command.is_empty() {
        rt.clients.startup = Some(rt.clients.launch(&options.command)?);
    }
    handle.insert_source(signals, |event, _, rt| {
        rt.wake |= Wake::SYSTEM;
        match event.signal() {
            Signal::SIGCHLD => rt.process(|rt| {
                rt.stop |= rt.clients.reap(&mut rt.notifications)?;
                Ok(())
            }),
            Signal::SIGHUP => rt.reload = true,
            _ => rt.stop = true,
        }
    })?;
    if let Some(path) = config_path {
        // Watch the directory so editors can replace the file by rename.
        use nix::sys::inotify::{AddWatchFlags as Watch, InitFlags, Inotify};
        let path = std::path::absolute(path)?;
        rt.management.config_path = Some(path.clone());
        let watch = || -> Result<Inotify> {
            let dir = path
                .parent()
                .ok_or("configuration path has no parent directory")?;
            // Start watching before Settings creates config.yaml for the first time.
            std::fs::create_dir_all(dir)?;
            let fd = Inotify::init(InitFlags::IN_NONBLOCK | InitFlags::IN_CLOEXEC)?;
            fd.add_watch(dir, Watch::IN_CLOSE_WRITE | Watch::IN_MOVED_TO)?;
            Ok(fd)
        };
        match watch() {
            Ok(watch) => {
                handle.insert_source(
                    Generic::new(watch, Interest::READ, Mode::Level),
                    move |_, fd, rt| {
                        rt.wake |= Wake::SYSTEM;
                        rt.reload |= fd.read_events()?.iter().any(|e| {
                            e.name.as_deref() == path.file_name()
                                || e.name.as_deref() == Some(std::ffi::OsStr::new("wmc.yaml"))
                                || e.mask.contains(Watch::IN_Q_OVERFLOW)
                        });
                        Ok(PostAction::Continue)
                    },
                )?;
            }
            Err(e) => eprintln!(
                "axial: cannot watch {}: {e} (use SIGHUP to reload)",
                path.display()
            ),
        }
    }

    let result = rt.drive(
        &mut event_loop,
        output.as_mut(),
        options.duration,
        options.frame_margin,
        &mut screens,
        reload,
    );
    let result = result.and_then(|()| {
        if let Some(csv) = &mut rt.stats_csv {
            csv.finish()?;
        }
        Ok(())
    });
    let Some(output) = output else {
        return result;
    };
    // Close the duplicated poll fd before returning the original fd to libseat.
    // Keep the session notifier alive until the DRM device has been returned.
    for token in drm_tokens {
        handle.remove(token);
    }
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
    pub inputs: Vec<Input>,
    pub(super) physical_seats: std::rc::Rc<[usize]>,
    pub(super) routes: crate::input::DeviceRoutes,
    clients: Clients,
    notifications: notifications::Notifications,
    window_seats: HashMap<WindowId, usize>,
    pub(super) management: management::Management,
    renderer: Renderer,
    pub stop: bool,
    reload: bool,
    error: Option<Box<dyn std::error::Error>>,
    drm_ready: Vec<usize>,
    resumed: bool,
    pub(super) pending_vt: Option<i32>,
    devices: Vec<UdevEvent>,
    auto_outputs: bool,
    controls: control::Controls,
    stats_csv: Option<Trace>,
    offscreens: HashMap<CaptureSource, Offscreen>,
    occlusion: axial_renderer::Occlusion,
    configured_outputs: bool,
    client_sync: std::collections::BTreeMap<String, axial_config::ClientSync>,
    notified: HashMap<WlSurface, demand::Notified>,
    captured: HashMap<WlSurface, bool>,
    wake: Wake,
}

impl<W: WindowManager> Runtime<W> {
    fn new(
        mut wm: W,
        mut renderer: Renderer,
        rect: axial_management::Rect,
        primary_icon: ViewportIcon,
        mut control: WaylandControl,
        input: Input,
        clients: Clients,
    ) -> Result<Self> {
        control.enable_dmabuf(renderer.dmabuf_formats(), renderer.dmabuf_device())?;
        for source in wm.shaders() {
            renderer.register_shader(source)?;
        }
        wm.set_viewport(0, rect);
        Ok(Self {
            desktop: Desktop::new(
                control.primary_output_name(),
                rect.size(),
                primary_icon,
                &renderer,
                wm.label_style(),
            )?,
            wm,
            control,
            inputs: vec![input],
            physical_seats: std::rc::Rc::from([0]),
            routes: Default::default(),
            clients,
            notifications: Default::default(),
            window_seats: Default::default(),
            management: Default::default(),
            renderer,
            stop: false,
            reload: false,
            error: None,
            drm_ready: Vec::new(),
            resumed: false,
            pending_vt: None,
            devices: Vec::new(),
            auto_outputs: false,
            controls: Default::default(),
            stats_csv: None,
            offscreens: HashMap::new(),
            occlusion: Default::default(),
            configured_outputs: false,
            client_sync: Default::default(),
            notified: Default::default(),
            captured: Default::default(),
            wake: Wake::empty(),
        })
    }

    fn register_wayland(
        &mut self,
        event_loop: &EventLoop<'_, Self>,
        clients: ListeningSocket,
    ) -> Result<()> {
        let handle = event_loop.handle();
        self.register_management(event_loop)?;
        if let Some(sync) = self.control.sync_fd()? {
            handle.insert_source(
                Generic::new(sync, Interest::READ, Mode::Level),
                |_, _, rt| {
                    rt.wake |= Wake::WAYLAND;
                    rt.process(|rt| {
                        rt.control.dispatch_sync()?;
                        rt.drain_wayland()
                    });
                    Ok(PostAction::Continue)
                },
            )?;
        }
        let display = Generic::new(self.control.event_fd()?, Interest::READ, Mode::Level);
        handle.insert_source(display, |_, _, rt| {
            rt.wake |= Wake::WAYLAND;
            rt.process(|rt| {
                rt.control.dispatch();
                rt.desktop.imports.retain(|buffer, _| !buffer.is_gone());
                rt.drain_wayland()
            });
            Ok(PostAction::Continue)
        })?;
        handle.insert_source(
            Generic::new(clients, Interest::READ, Mode::Level),
            |_, socket, rt| {
                rt.wake |= Wake::WAYLAND;
                rt.process(|rt| Ok(rt.control.accept(socket, |pid| rt.clients.role(pid))?));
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

    // Only called from the single submission point, with no GPU work pending.
    fn offscreen_target(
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
        let target = self.renderer.create_offscreen(size)?;
        self.offscreens.insert(
            source,
            Offscreen {
                publication,
                window: None,
                size,
                target,
            },
        );
        Ok(target)
    }

    fn collect_offscreens(&mut self) {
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

    fn submit_image(
        &mut self,
        source: CaptureSource,
        target: RenderTargetId,
        list: &crate::draw::DrawList,
        time: f32,
        local: bool,
        front: Option<Front>,
    ) -> Result<bool> {
        let destination = self
            .control
            .gpu_destination()
            .map(|dst| self.desktop.imports[&dst.dmabuf.weak()].attach(dst.clone(), false, None));
        let viewport = match source {
            CaptureSource::Virtual(id) => Some(id),
            CaptureSource::Physical(i) => Some(self.desktop.outputs[i].viewport),
            CaptureSource::Window(_) => None,
        };
        let (composition, world) = if let Some(id) = viewport {
            let scene = &mut self.desktop.viewport_mut(id).scene;
            let shared = scene.camera.is_some_and(|camera| camera.scale == 1.);
            (
                &mut scene.composition,
                shared.then_some(&mut self.occlusion),
            )
        } else {
            let window = self.offscreens.get_mut(&source).expect("window target");
            (window.window.get_or_insert_default().as_mut(), None)
        };
        let mut frame = composition.prepare_view(
            &self.renderer,
            target,
            &list.items,
            list.cursor_start,
            world,
        );
        match front {
            Some(Front::Debug(id)) => frame.debug_front = Some(id),
            Some(Front::Reuse(id))
                if self.renderer.displays(id, frame.revision)
                    && !list.surfaces.presentation_requested() =>
            {
                return Ok(false);
            }
            _ => {}
        }
        let regions = self
            .control
            .copy_regions(source, frame.revision, |old| frame.capture_damage(old));
        if let Some(dst) = destination {
            self.renderer.render_to_dmabuf(frame, time, dst, &regions)
        } else if regions.is_empty() && !local {
            self.renderer.render(frame, time)
        } else {
            self.renderer
                .read_regions(frame, time, (!local).then_some(regions.as_slice()))
                .map(|_| ())
        }?;
        Ok(true)
    }

    fn capture_window(&mut self, id: u64, now: Instant, time: f32) -> Result<bool> {
        let source = CaptureSource::Window(id);
        let cursor = self
            .control
            .begin_copy(source, true)
            .expect("scheduled window capture");
        let submit: Result<()> = (|| {
            let hit = if cursor && !self.control.locked() {
                let layout = self.wm.layout(&self.desktop.view(&self.control), now);
                self.desktop.hit(&layout, None)?
            } else {
                None
            };
            let (list, size) = self.desktop.draw_window(WindowId(id), hit)?;
            self.renderer.validate_viewport(size)?;
            let target = self.offscreen_target(source, size)?;
            self.submit_image(source, target, &list, time, false, None)?;
            self.grant_capture(&list.surfaces);
            self.control.begin_frame(source, list.surfaces);
            Ok(())
        })();
        match submit {
            Ok(()) => Ok(true),
            Err(e) if is_device_lost(e.as_ref()) => Err(e),
            Err(e) => {
                self.control.fail_copy(source);
                eprintln!("axial: window capture failed: {e}");
                Ok(false)
            }
        }
    }

    fn finish_offscreen(
        &mut self,
        physical_copy: Option<usize>,
        frame: Option<axial_renderer::Readback>,
    ) -> Result<()> {
        let now = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .into();
        self.control.finish_gpu_copy(Some(now));
        if let Some(result) = frame {
            self.complete_capture(physical_copy.unwrap_or(0), result, Some(now))?;
        }
        if physical_copy.is_none() {
            self.control.finish_frame(0, Some(now));
        }
        Ok(())
    }

    fn complete_capture(
        &mut self,
        output: usize,
        frame: axial_renderer::Readback,
        timestamp: Option<Duration>,
    ) -> Result<()> {
        let result = self.renderer.with_readback(frame, |id, parts| {
            self.control
                .finish_screencopy(output, timestamp.map(|at| (parts, at)));
            self.controls.local_readback(output, id, &parts[0].1)
        });
        match result {
            Ok(Some(local)) => self.controls.complete(output, Ok(local)),
            Ok(None) => Ok(()),
            Err(e) => {
                self.control.finish_screencopy(output, None);
                self.controls.complete(output, Err(e))
            }
        }
    }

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
                eprintln!("axial: skipping unavailable {}: {e}", port.name);
            }
        }
        Ok(())
    }

    fn add_screen(&mut self, screens: &mut Vec<Screen>, display: output::Display) -> Result<()> {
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
                .expect("primary viewport already exists");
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
        let viewport = self.desktop.insert_viewport(view);
        self.wm.set_viewport(viewport, rect);
        self.desktop.outputs.push(crate::desktop::DisplayBinding {
            viewport,
            connected: true,
        });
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

    fn present(
        &mut self,
        kms: &mut KmsOutput,
        index: usize,
        screen: &mut Screen,
        active: bool,
        lock: Option<ObjectId>,
        frame: CompletedFrame,
    ) -> Result<()> {
        let error = if active && self.pending_vt.is_none() && kms.connected_mode(index).is_some() {
            match kms.present(index, usize::from(frame.target == screen.targets[1])) {
                Ok(()) => {
                    self.control.queue_flip(index);
                    screen.flip = Some(Flip {
                        deadline: Some(Instant::now() + FRAME_TIMEOUT),
                        timing: self.renderer.timing(),
                        lock,
                        readback: frame.readback,
                    });
                    return Ok(());
                }
                Err(e) => Some(e),
            }
        } else {
            None
        };

        let viewport = self.desktop.outputs[index].viewport;
        if let Some(stats) = &mut self.desktop.viewport_mut(viewport).stats {
            stats.discarded += 1;
        }
        self.control.finish_frame(index, None);
        if let Some(result) = frame.readback {
            self.complete_capture(index, result, None)?;
        }
        if let Some(error) = error {
            screen.dirty = true;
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
            screen.retry.failed(error.into())?;
        }
        Ok(())
    }

    fn drive(
        &mut self,
        event_loop: &mut EventLoop<'_, Self>,
        mut output: Option<&mut KmsOutput>,
        duration: Option<Duration>,
        mut margin: Duration,
        screens: &mut Vec<Screen>,
        mut reload: impl FnMut(&mut W, &mut LiveSettings) -> Result<Reload>,
    ) -> Result<()> {
        let start = Instant::now();
        let end = duration
            .map(|d| start.checked_add(d).ok_or("duration is too long"))
            .transpose()?;
        let mut gpu: Option<Submission> = None;
        let mut pause_deadline = None;
        let mut scheduler = demand::Schedule::default();
        let x11 = self.clients.x11.is_some();
        let mut watching_appearance = false;
        let mut timeout = Some(Duration::ZERO);
        loop {
            if !watching_appearance && (x11 || self.wm.follows_appearance()) {
                appearance::subscribe(event_loop, x11)?;
                watching_appearance = true;
            }
            let before = self.stats_csv.as_ref().map(|_| Instant::now());
            event_loop.dispatch(timeout, self)?;
            let mut sources = std::mem::take(&mut self.wake);
            if let (Some(csv), Some(before)) = (&mut self.stats_csv, before) {
                if timeout.is_some_and(|delay| before.elapsed() >= delay) {
                    sources |= Wake::DEADLINE;
                }
                csv.event("wake", sources)?;
            }
            if let Some(error) = self.error.take() {
                return Err(error);
            }
            self.repeat_key(Instant::now())?;
            self.poll_close_holds(Instant::now());
            let mut active = output.as_ref().is_none_or(|kms| kms.is_active());
            if !active || self.resumed {
                pause_deadline = None;
            } else if let Some(deadline) = pause_deadline {
                // Switching to the current VT can succeed without a pause event.
                if Instant::now() >= deadline {
                    pause_deadline = None;
                    self.resumed = true;
                } else {
                    active = false;
                }
            }
            if active && let Some(kms) = output.as_deref_mut() {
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
                    for event in self.devices.drain(..) {
                        kms.check_device(event)?;
                    }
                    if self.auto_outputs {
                        self.discover_outputs(kms, screens)?;
                    }
                }
            }
            self.drain_wayland()?;
            self.publish_management();
            let now = Instant::now();
            self.stop |= end.is_some_and(|until| now >= until);

            while let Some(card) = self.drm_ready.pop() {
                let kms = output
                    .as_deref_mut()
                    .expect("only physical cards report flips");
                for (index, timestamp, sequence) in kms.receive_page_flips(card)? {
                    let flip = screens[index]
                        .flip
                        .take()
                        .expect("KMS retired a queued flip");
                    let stamp: Duration = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                        .now()
                        .into();
                    screens[index]
                        .clock
                        .presented(Instant::now() - stamp.saturating_sub(timestamp));
                    if let Some(submission) = flip.timing {
                        let id = self.desktop.outputs[index].viewport;
                        if let Some(csv) = &mut self.stats_csv {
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
                            .as_mut()
                            .expect(
                                "output statistics are enabled when a timed submission is pending",
                            )
                            .flip(submission, timestamp);
                    }
                    self.control.covered(index, flip.lock);
                    self.control.finish_flip(index, timestamp, sequence);
                    if let Some(result) = flip.readback {
                        self.complete_capture(index, result, Some(timestamp))?;
                    }
                    screens[index].retry = Retry::default();
                }
            }
            if sources.contains(Wake::GPU)
                && let Some(completed) = self.renderer.poll_completion()?
            {
                let job = gpu.take().expect("GPU completed an outstanding submission");
                if let Some(timing) = self.renderer.timing() {
                    if let Some(csv) = &mut self.stats_csv {
                        csv.complete(timing.frame_id, completed.gpu_time)?;
                    }
                    if let Some((view, layout, draw, reasons)) = job.measure
                        && let Some(stats) = self
                            .desktop
                            .views
                            .get_mut(&view)
                            .and_then(|v| v.stats.as_mut())
                    {
                        stats.complete(timing, completed.gpu_time, layout, draw, reasons);
                    }
                }
                let submitted = self.renderer.last_submit();
                match (completed.target, output.as_deref_mut()) {
                    (RenderTargetId::Output(_), Some(kms)) => {
                        let index = job.source.output();
                        let screen = &mut screens[index];
                        self.present(kms, index, screen, active, job.lock, completed)?;
                        if screen.flip.is_some() {
                            screen.clock.complete(submitted, Instant::now(), false);
                        }
                    }
                    (RenderTargetId::Output(_), None) => {
                        self.finish_offscreen(None, completed.readback)?;
                        screens[0].clock.complete(submitted, Instant::now(), true);
                        screens[0].retry = Retry::default();
                        self.control.covered(0, job.lock);
                    }
                    (RenderTargetId::Offscreen(_), _) => {
                        self.finish_offscreen(job.source.physical(), completed.readback)?;
                        scheduler.capture.observe(job.started.elapsed());
                    }
                }
            }
            if gpu.as_ref().is_some_and(|job| now >= job.deadline) {
                return Err("GPU completion timed out, refusing to reuse the target".into());
            }
            if active && let Some(kms) = output.as_deref_mut() {
                for (i, screen) in screens.iter_mut().enumerate() {
                    if let Some(flip) = &mut screen.flip
                        && flip.deadline.is_some_and(|at| now >= at)
                    {
                        kms.refresh_connector(i)?;
                        if kms.connected_mode(i).is_some() {
                            return Err(format!(
                                "KMS page flip timed out on output {i}, refusing to reuse the target"
                            ).into());
                        }
                        // Keep the scanout queued until a real flip arrives.
                        flip.deadline = None;
                        eprintln!("axial: output {i} disconnected with an outstanding flip");
                        if let Some(result) = flip.readback.take() {
                            self.complete_capture(i, result, None)?;
                        }
                    }
                    // A replacement panel can have identical timings and a different pixel order.
                    let connected = kms.connected_mode(i);
                    if connected != Some(screen.mode) && self.desktop.outputs[i].connected {
                        self.control.disconnect_output(i);
                        let viewport = self.desktop.outputs[i].viewport;
                        self.controls
                            .stop_captures(|id| id == viewport, "output disconnected");
                        self.desktop.outputs[i].connected = false;
                        screen.clock.restart();
                        self.drain_wayland()?;
                        screen.retry = Retry::default();
                    }
                    if gpu.is_none() && connected.is_none() {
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
                            Err(e) if is_device_lost(e.as_ref()) => return Err(e),
                            Err(e) => eprintln!("axial: output {i} mode change failed: {e}"),
                        }
                    }
                    if !self.desktop.outputs[i].connected
                        && let Some(mode) = kms.connected_mode(i)
                    {
                        self.control.reconnect_output(i, mode)?;
                        screen.mode = mode;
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
                if let Some(id) = self
                    .desktop
                    .outputs
                    .iter()
                    .find(|o| o.connected)
                    .map(|o| o.viewport)
                {
                    for &index in self.physical_seats.clone().iter() {
                        let viewport = self.seat_viewport(index);
                        let output = self
                            .desktop
                            .output_for(viewport)
                            .expect("physical viewport");
                        if !self.desktop.outputs[output].connected
                            && self.wm.can_switch_viewport(index)
                        {
                            self.on_physical_seat(index, |rt| {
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
            }
            let flip_deadline = if active {
                screens
                    .iter()
                    .filter_map(|s| s.flip.as_ref()?.deadline)
                    .min()
            } else {
                None
            };

            // Quiesce physical presentation before libseat can revoke DRM master.
            // Keep dispatching until submitted flips really retire.
            if active
                && !self.stop
                && gpu.is_none()
                && flip_deadline.is_none()
                && let Some(vt) = self.pending_vt.take()
                && let Some(kms) = output.as_deref_mut()
            {
                match kms.switch_vt(vt) {
                    Ok(()) => {
                        active = false;
                        pause_deadline = Some(Instant::now() + Duration::from_secs(1));
                    }
                    Err(e) => {
                        eprintln!("axial: cannot switch to tty{vt}: {e}");
                        self.desktop.dirty |= Damage::OUTPUT;
                    }
                }
            }
            if gpu.is_none() {
                self.control.confirm_lock();
            }
            // A completed submission no longer references the old shader set.
            if self.reload
                && gpu.is_none()
                && self.inputs.iter().all(Input::idle)
                && self.routes.idle()
            {
                self.reload = false;
                let (font, palette) = self.wm.label_style();
                let old_font = font.to_owned();
                let mut seats = None;
                let mut result = reload(
                    &mut self.wm,
                    &mut LiveSettings {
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
                    if update.changed.contains(&"outputs.sync")
                        || update.changed.contains(&"client_sync")
                    {
                        self.notified.clear();
                    }
                    self.client_sync = std::mem::take(&mut update.client_sync);
                    margin = update.frame_margin;
                    if self.configured_outputs && update.changed.contains(&"outputs.sync") {
                        for (screen, config) in screens.iter_mut().zip(&update.outputs) {
                            screen.clock.configure(config);
                        }
                    }
                }
                if let Ok(update) = &result
                    && !update.changed.is_empty()
                {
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
                self.notifications.report(result);
            }
            self.collect_temporary_views();
            if gpu.is_none() {
                self.collect_offscreens();
            }
            let animation_deadline = self.wm.expire_animations(now);
            // The one submission point. No input/DRM callback may render halfway
            // through a batch of related commits or WM operations.
            let mut plans = demand::Plans::new();
            self.damage_views(screens, now, &mut plans)?;
            let preview_interval = self
                .desktop
                .thumbnail_fps
                .filter(|&fps| fps > 0)
                .map(|fps| Duration::from_secs_f64(1. / f64::from(fps)));
            let started = Instant::now();
            let work = if self.stop || gpu.is_some() {
                Next::Wait(None)
            } else {
                scheduler.next(self, screens, output.as_deref(), active, started, margin)
            };
            if let Next::Window(id) = work {
                if self.capture_window(id, now, start.elapsed().as_secs_f32())? {
                    if let Some(csv) = &mut self.stats_csv {
                        csv.submit(
                            format_args!("window-{id}"),
                            self.renderer.timing().expect("CSV enables timing"),
                            None,
                            Damage::CAPTURE,
                        )?;
                    }
                    gpu = Some(Submission {
                        started,
                        deadline: Instant::now() + FRAME_TIMEOUT,
                        source: CaptureSource::Window(id),
                        lock: None,
                        measure: None,
                    });
                }
            } else if let Next::View { viewport, target } = work {
                let source = self.desktop.capture_source(viewport);
                let output_id = source.output();
                let offscreen_due = target.is_none();
                let physical_copy = source.physical().filter(|_| offscreen_due);
                let target = match target {
                    Some(id) => Ok(id),
                    None => self.offscreen_target(source, self.desktop.views[&viewport].size),
                };
                let plan = plans
                    .entry(viewport)
                    .or_insert_with(|| self.prepare(viewport, now));
                let layout = &plan.layout;
                let layout_time = plan.layout_time.take();
                let locked = self.control.locked() && matches!(source, CaptureSource::Physical(_));
                // Surface pixels alone cannot change the hit under a stationary pointer.
                if !locked
                    && !offscreen_due
                    && (layout.next_frame
                        || self.desktop.views[&viewport].reasons != Damage::SURFACE)
                {
                    for &index in self.physical_seats.clone().iter() {
                        if self.seat_viewport(index) == viewport {
                            self.on_physical_seat(index, |rt| rt.refresh_pointer(layout))?;
                            self.drain_wayland()?;
                        }
                    }
                }
                let copy = self.control.begin_copy(source, offscreen_due);
                let cursor = copy.unwrap_or(true);
                let gpu_copy = self.control.gpu_destination().is_some();
                let (mut list, draw_time) = if let Some(prepared) =
                    plan.draw.take_if(|(list, _)| {
                        !locked
                            && list.cursor_start.is_some() == cursor
                            && self.desktop.dirty.is_empty()
                    }) {
                    prepared
                } else {
                    let start = self.renderer.timing().map(|_| Instant::now());
                    let list = if locked {
                        self.draw_lock(output_id)
                    } else {
                        self.draw_viewport(layout, viewport, cursor, now)?
                    };
                    (list, start.map(|s| s.elapsed()))
                };
                let animate = list.next_frame || list.cursor_animation;
                let view = &self.desktop.views[&viewport];
                if !locked
                    && self.stats_csv.is_none()
                    && let Some(stats) = &view.stats
                {
                    let hz = self
                        .desktop
                        .output_for(viewport)
                        .map(|i| screens[i].mode.refresh_millihz);
                    let at = list.cursor_start.unwrap_or(list.items.len());
                    list.items
                        .insert(at, stats.overlay(&self.renderer, viewport, view.size, hz)?);
                    if let Some(start) = &mut list.cursor_start {
                        *start += 1;
                    }
                }
                let time = start.elapsed().as_secs_f32();
                let local = physical_copy.is_none()
                    && !gpu_copy
                    && cursor
                    && self.controls.begin_capture(viewport, output_id, view.size);
                let capture = local || copy.is_some();
                let camera = (!locked).then_some(layout.render_camera);
                let submission = target.and_then(|target| {
                    let view = self.desktop.viewport_mut(viewport);
                    let scene = &mut view.scene;
                    if locked || scene.camera != camera {
                        scene.composition = Default::default();
                        scene.camera = camera;
                    }
                    // The available back buffer can lag behind the image on screen.
                    let displayed = output
                        .as_deref()
                        .and_then(|kms| kms.front_target(output_id))
                        .map(|slot| screens[output_id].targets[slot]);
                    let front = if scene.debug_damage
                        && !locked
                        && !local
                        && !gpu_copy
                        && (copy.is_none() || self.control.screenshot_only(source))
                    {
                        displayed.map(Front::Debug)
                    } else if !capture
                        && !offscreen_due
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
                    self.submit_image(source, target, &list, time, local, front)
                });
                match submission {
                    Ok(false) => {
                        self.control.unchanged(&list.surfaces);
                        screens[output_id].clock.skip();
                        self.desktop.viewport_mut(viewport).reasons = Damage::empty();
                        screens[output_id].dirty = false;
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
                        if physical_copy.is_none() {
                            view.reasons = if animate {
                                Damage::ANIMATION
                            } else {
                                Damage::empty()
                            };
                        }
                        let measure = if let Some(stats) = &mut view.stats {
                            if self
                                .control
                                .pending_callbacks(&list.surfaces)
                                .next()
                                .is_some()
                            {
                                reasons |= Damage::CALLBACK;
                            }
                            if let Some(csv) = &mut self.stats_csv {
                                csv.submit(
                                    viewport,
                                    self.renderer.timing().expect("CSV enables timing"),
                                    layout_time.zip(draw_time),
                                    reasons,
                                )?;
                            }
                            stats.submitted += 1;
                            let (layout, draw) =
                                layout_time.zip(draw_time).expect("timed viewport");
                            Some((viewport, layout, draw, reasons))
                        } else {
                            None
                        };
                        if animate {
                            self.control.damage_captures(source, !list.next_frame);
                        }
                        if physical_copy.is_none() {
                            if offscreen_due {
                                self.grant_capture(&list.surfaces);
                            }
                            self.control.begin_frame(source, list.surfaces);
                        }
                        if !offscreen_due {
                            screens[output_id].dirty = animate;
                            screens[output_id]
                                .clock
                                .submitted(self.renderer.last_submit() - started);
                        }
                        gpu = Some(Submission {
                            started,
                            deadline: Instant::now() + FRAME_TIMEOUT,
                            source,
                            lock: self.control.lock_id(),
                            measure,
                        });
                    }
                    Err(e) if is_device_lost(e.as_ref()) => return Err(e),
                    Err(e) if capture => {
                        self.control.fail_copy(source);
                        if gpu_copy {
                            eprintln!("axial: failed to copy into DMA-BUF: {e}");
                        } else if local {
                            self.controls.complete(output_id, Err(e))?;
                        } else {
                            screens[output_id].retry.failed(e)?;
                        }
                    }
                    Err(e) => {
                        screens[output_id].dirty = true;
                        screens[output_id].retry.failed(e)?;
                    }
                }
            }
            // Confirm callbacks once, after a successful submission or an unchanged image.
            let callback_wake =
                self.callbacks(screens, Instant::now(), preview_interval, active, margin);
            // Timings taken by the rendering path are already on the submit row.
            if let Some(csv) = &mut self.stats_csv {
                for (&id, plan) in &plans {
                    let list = plan.draw.as_ref().and_then(|(_, time)| *time);
                    if plan.layout_time.is_some() || list.is_some() {
                        csv.inspect(id, plan.layout_time, list)?;
                    }
                }
            }
            let idle = self
                .control
                .idle_deadline(now, self.idle_inhibited(now, &plans)?);
            self.control.flush()?;
            let now = Instant::now();
            let end = end.filter(|_| !self.stop);
            let wake = match work {
                Next::Wait(at) => at,
                _ if gpu.is_none() => Some(now),
                _ => None,
            };
            if self.stop && gpu.is_none() && flip_deadline.is_none() {
                return Ok(());
            }
            timeout = [
                animation_deadline,
                gpu.as_ref().map(|job| job.deadline),
                flip_deadline,
                pause_deadline,
                end,
                self.inputs.iter().filter_map(Input::key_deadline).min(),
                callback_wake,
                idle,
                wake,
            ]
            .into_iter()
            .flatten()
            .min()
            .map(|at| at.saturating_duration_since(now));
        }
    }

    fn window_seat(&self, id: WindowId) -> usize {
        let top = &self.desktop.windows[&id];
        let focused = |surface: &WlSurface| {
            self.control
                .toplevel_seat(surface)
                .and_then(|name| self.assigned_seat(name))
        };
        focused(top.wl_surface())
            .or_else(|| {
                let (parent, _) = self.desktop.view(&self.control).parent(id)?;
                focused(self.desktop.windows[&parent].wl_surface())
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
                    let Some(window) = id(&top) else {
                        continue;
                    };
                    self.window_seats.remove(&window);
                    self.management.forget(window.get());
                    self.desktop
                        .x11_popups
                        .retain(|(parent, _, _)| *parent != top);
                    self.desktop.windows.remove(&window);
                    self.desktop.blur.windows.remove(&window);
                    self.desktop.dirty |= Damage::WM;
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
                WlEvent::Popup(request) => popups.push(request),
                WlEvent::LayersChanged => {
                    layers_changed = true;
                    self.desktop.dirty |= Damage::TREE;
                }
                WlEvent::SurfaceCommitted(commit) => {
                    if let Some(event) = self.desktop.commit(
                        &self.renderer,
                        &mut self.control,
                        commit,
                        self.stats_csv.as_mut(),
                    )? {
                        updates.push((0, event));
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
                if !self.desktop.windows.contains_key(&id) {
                    continue;
                }
                seat = self.window_seat(id);
                if matches!(event, Event::WindowMapped(_)) {
                    self.control.map_x11(&self.desktop.windows[&id]);
                    self.window_seats.insert(id, seat);
                }
            }
            if seat != 0 {
                self.control.select_seat(seat);
            }
            if self.current(event) {
                self.update(event)?;
            }
            if seat != 0 {
                self.control.select_seat(0);
            }
        }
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
            for &index in self.physical_seats.clone().iter() {
                self.control.select_seat(index);
                self.lock_focus();
            }
            self.control.select_seat(0);
        }
        // Hit-test against all committed geometry and lock changes in this batch.
        while let Some((name, surface, local)) = self.control.take_pointer_warp() {
            if let Some(seat) = self.assigned_seat(&name) {
                let previous = self.control.selected_seat();
                self.control.select_seat(seat);
                self.warp_pointer(surface, local)?;
                self.control.select_seat(previous);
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
            | Event::WindowDragRequest { window: w, .. } => self.desktop.windows.contains_key(&w),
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
                .windows
                .get(&w)
                .is_some_and(|top| self.desktop.mapped(top.wl_surface())),
            Event::WindowUnmapped(w) => self
                .desktop
                .windows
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

    fn apply_response(&mut self, response: WmResponse) -> Result<InputDisposition> {
        self.management.changed |= response.redraw || !response.actions.is_empty();
        if response.redraw {
            self.desktop.dirty |= Damage::WM;
        }
        for action in response.actions {
            match action {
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

    pub(super) fn switch_output(&mut self, viewport: usize) -> Result<()> {
        let index = self.control.selected_seat();
        if index == 0 {
            self.desktop.active = viewport;
        }
        self.assign_viewport(index, Some(viewport))?;
        self.refresh_focus();
        Ok(())
    }

    pub(super) fn claim_input(&mut self, surface: &WlSurface, time: u32) -> bool {
        let Ok(displaced) = self.control.claim_input(surface, time) else {
            return false;
        };
        if let Some(old) = displaced
            && let Some(window) = self.inputs[old].window
            && let Some(top) = self.desktop.windows.get(&window)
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

    fn focus(&mut self, id: Option<WindowId>) -> Result<()> {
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

    pub(super) fn set_focus(&mut self, target: Option<WlSurface>) {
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
                self.control.activate(&self.desktop.windows[&id], active);
            }
        }
        self.control.focus(target);
        self.desktop.dirty |= Damage::WM;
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
