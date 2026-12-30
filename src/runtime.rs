use crate::desktop::{Damage, ViewportIcon};
use crate::stats::{Trace, Wake};
use axial_config::{ClientScheduling, PhysicalSeat, Scheduling};
use axial_core::{Event, InputDisposition, WindowId};
use axial_wm::{Action, DesktopView as _, WindowManager, WmResponse};
use smithay::utils::Transform as OutputTransform;
use std::{
    collections::HashMap,
    ffi::OsString,
    time::{Duration, Instant},
};

use axial_renderer::{
    CompletedFrame, DrawMode, Readback, RenderTargetId, Renderer, Rotation, ShaderSource,
    SubmissionTime, is_device_lost,
};
use axial_wl::{
    CapturePass, CaptureSource, CopyBatch, Decorations, KeyboardConfig, KmsOutput, OutputMode,
    Toplevel, ToplevelRequest, WaylandControl, WlEvent,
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
    Result,
    desktop::Desktop,
    input::Input,
    output::{self, TARGETS},
};

mod appearance;
mod clients;
mod close;
mod control;
mod demand;
mod live;
mod management;
mod media;
mod notifications;
mod outputs;
mod portal;
mod presentation;
mod schedule;
mod submit;
#[cfg(test)]
mod tests;
mod wayland;

use clients::Clients;
pub(crate) use close::CloseHold;
use demand::Next;
pub use live::{LiveSettings, Reload};

const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_millis(16);
const MAX_ATTEMPTS: u8 = 3;

enum Front {
    Debug(RenderTargetId),
    Reuse(RenderTargetId),
}

#[derive(Default)]
pub struct Options {
    pub shaders: Vec<ShaderSource>,
    pub rotations: std::collections::BTreeMap<String, OutputTransform>,
    pub subpixel: std::collections::BTreeMap<String, smithay::output::Subpixel>,
    pub output: Option<output::OutputConfig>,
    pub secondary: Vec<output::OutputConfig>,
    pub hz: Option<u32>,
    pub duration: Option<Duration>,
    pub command: Vec<OsString>,
    pub greeter: bool,
    pub shell: Vec<OsString>,
    pub shell_helpers: Vec<std::fs::Metadata>,
    pub clipboard_helpers: Vec<std::fs::Metadata>,
    pub single_seat_apps: Vec<std::fs::Metadata>,
    pub headless: Option<[u32; 2]>,
    pub gpu: Option<std::path::PathBuf>,
    pub preallocated_seats: usize,
    pub scheduling: Scheduling,
    pub thumbnail_fps: Option<u8>,
    pub agents: Vec<String>,
    pub stats: bool,
    pub stats_csv: Option<std::path::PathBuf>,
    pub capture: bool,
    pub mcp: bool,
    pub xwayland: bool,
    pub rd_server: Option<std::net::IpAddr>,
    pub screencopy: bool,
    pub decorations: Decorations,
    pub physical_seats: Vec<PhysicalSeat>,
    pub keyboard: KeyboardConfig,
    pub im_module: Option<OsString>,
}

impl Options {
    pub fn use_saved_outputs(&self) -> bool {
        self.headless.is_none() && self.auto_outputs()
    }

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

type PointerImages = HashMap<CaptureSource, (crate::draw::DrawList, [u32; 2])>;

struct Offscreen {
    publication: Option<u64>,
    composition: Option<Box<axial_renderer::Composition>>,
    size: [u32; 2],
    target: RenderTargetId,
}

// One render is outstanding per device. Only a successful commit transfers
// the lock acknowledgement and readback to the output's pending flip.
struct Submission {
    started: Instant,
    deadline: Instant,
    copy: CopyBatch,
    lock: Option<ObjectId>,
    revoked: bool,
    measure: Option<ViewFrame>,
}

// Keep the source and its dimensions until the GPU finishes. A virtual
// viewport can be resized or removed while the submission is in flight.
struct ViewFrame {
    viewport: usize,
    size: [u32; 2],
    reasons: Damage,
    cpu: Option<(Duration, Duration)>,
}

struct Flip {
    // Disconnect cancels the timeout, not KMS ownership.
    deadline: Option<Instant>,
    presentation: Option<Presentation>,
}

struct Presentation {
    timing: Option<SubmissionTime>,
    lock: Option<ObjectId>,
    readback: Option<(Readback, CopyBatch)>,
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
            .and_then(|flip| flip.presentation.as_ref())
            .is_none_or(|frame| frame.readback.is_none())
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

// The only owner of work spanning dispatches. KMS stays borrowed until all
// pending work has retired, so the session can release DRM after the loop.
struct Frames<'a> {
    start: Instant,
    kms: Option<&'a mut KmsOutput>,
    screens: Vec<Screen>,
    gpu: Option<Submission>,
    schedule: demand::Schedule,
    original_schedule: Option<Scheduling>,
    flip_deadline: Option<Instant>,
    drain_deadline: Option<Instant>,
    pause_deadline: Option<Instant>,
}

impl Frames<'_> {
    fn busy(&self) -> bool {
        self.gpu.is_some() || self.screens.iter().any(|s| s.flip.is_some())
    }
}

pub fn run<W: WindowManager<crate::Snapshot> + 'static>(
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
        let greeter_rd = options.greeter.then_some(options.rd_server).flatten();
        handle.insert_source(notifier, move |event, _, rt| {
            rt.wake |= Wake::SYSTEM;
            rt.process(|rt| match event {
                SessionEvent::PauseSession => {
                    if greeter_rd.is_some() {
                        rt.clients.stop_greeter_rd()?;
                    }
                    rt.pending_vt = None;
                    rt.control.suspend_outputs();
                    input.suspend();
                    rt.routes.clear();
                    for slot in 0..rt.physical_seats.len() {
                        let index = rt.physical_seats[slot];
                        rt.reset_input(index)?;
                    }
                    Ok(())
                }
                SessionEvent::ActivateSession => {
                    input.resume().map_err(|_| "cannot resume libinput")?;
                    rt.resumed = true;
                    if rt.is_greeter() {
                        rt.refresh_all_focus();
                        if !rt.greeter_local() {
                            rt.clients.set_rd(greeter_rd, &mut rt.notifications);
                        }
                    }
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
    renderer.prepare_shaders(&options.shaders)?.install();
    renderer.notify_completion(move || ping.ping())?;
    let mut control = WaylandControl::new(
        &primary,
        mode,
        &options.keyboard,
        options.decorations,
        &options.physical_seats[0].name,
    )?;
    let size = if output.is_some() && !options.greeter {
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
    if !options.greeter && std::path::Path::new(Clients::BELL_PLAYER).is_file() {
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
    rt.clients.greeter = options.greeter;
    rt.stats_overlay = options.stats;
    rt.shaders = options.shaders;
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
    rt.scheduling = options.scheduling;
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

    let display = rt.clients.display.to_string_lossy();
    if options.greeter {
        eprintln!("Axial greeter listening on {display}");
    } else {
        eprintln!("Axial listening on {display}. Ctrl+Alt+Esc to exit.");
    }
    // run.sh starts a private bus before bind_auto chooses the Wayland socket.
    // Publish it before the shell or IME can activate the portal backend.
    if !options.greeter && std::env::var_os("AXIAL_PRIVATE_BUS").is_some() {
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
        if let Some(path) = config_path
            && let Err(error) = rt.start_portal(&event_loop, path)
        {
            eprintln!("axial: global shortcuts unavailable: {error}");
        }
    }
    handle.insert_source(signals, |event, _, rt| {
        rt.wake |= Wake::SYSTEM;
        match event.signal() {
            Signal::SIGCHLD => rt.process(|rt| {
                rt.stop |= rt.clients.reap(&mut rt.notifications, |pid, status| {
                    rt.portal
                        .as_mut()
                        .is_some_and(|portal| portal.exited(pid, status, &mut rt.reload))
                })?;
                Ok(())
            }),
            Signal::SIGHUP => rt.reload = !rt.is_greeter(),
            _ => rt.stop = true,
        }
    })?;
    if let Some(path) = config_path {
        // Watch the directory so editors can replace the file by rename.
        use nix::sys::inotify::{AddWatchFlags as Watch, InitFlags, Inotify};
        let path = std::path::absolute(path)?;
        rt.control.enable_settings(
            path.clone(),
            rt.scheduling
                .outputs
                .iter()
                .map(|o| o.connector.clone())
                .collect(),
            options.capture,
        );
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

    // greetd starts the user's compositor only after this process exits.
    // Keep both greeter startup failures and normal exit on the KMS cleanup path.
    let result = (|| {
        if options.greeter {
            rt.clients.start_greeter(&options.command)?;
        } else {
            rt.connect_input_methods();
            if !options.shell.is_empty() {
                rt.clients
                    .start_shell(&options.shell, options.shell_helpers)?;
            }
            if !options.command.is_empty() {
                rt.clients.startup = Some(rt.clients.launch(&options.command)?);
            }
        }
        rt.clients.set_rd(options.rd_server, &mut rt.notifications);
        rt.drive(
            &mut event_loop,
            output.as_mut(),
            options.duration,
            screens,
            reload,
        )
    })();
    let result = match (result, rt.clients.stop_greeter()) {
        (Err(e), Err(cleanup)) => {
            Err(format!("{e}, greeter cleanup also failed: {cleanup}").into())
        }
        (run, close) => run.and(close),
    };
    let result = result.and_then(|()| {
        if let Some(csv) = rt.stats_csv.take() {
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
    pub(super) physical_seats: Vec<usize>,
    pub(super) routes: crate::input::DeviceRoutes,
    clients: Clients,
    pub(super) portal: Option<portal::Portal>,
    media: media::MediaControls,
    notifications: notifications::Notifications,
    window_seats: HashMap<WindowId, usize>,
    pub(super) management: management::Management,
    renderer: Renderer,
    shaders: Vec<ShaderSource>,
    pub stop: bool,
    reload: bool,
    error: Option<Box<dyn std::error::Error>>,
    drm_ready: Vec<usize>,
    resumed: bool,
    pub(super) pending_vt: Option<i32>,
    devices: Vec<UdevEvent>,
    auto_outputs: bool,
    controls: control::Controls,
    stats_overlay: bool,
    stats_csv: Option<Trace>,
    offscreens: HashMap<CaptureSource, Offscreen>,
    scheduling: Scheduling,
    notified: HashMap<WlSurface, demand::Notified>,
    captured: HashMap<WlSurface, bool>,
    wake: Wake,
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    fn new(
        mut wm: W,
        renderer: Renderer,
        rect: axial_management::Rect,
        primary_icon: ViewportIcon,
        mut control: WaylandControl,
        input: Input,
        clients: Clients,
    ) -> Result<Self> {
        control.enable_dmabuf(renderer.dmabuf_formats(), renderer.dmabuf_device())?;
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
            physical_seats: vec![0],
            routes: Default::default(),
            clients,
            portal: None,
            media: Default::default(),
            notifications: Default::default(),
            window_seats: Default::default(),
            management: Default::default(),
            renderer,
            shaders: Vec::new(),
            stop: false,
            reload: false,
            error: None,
            drm_ready: Vec::new(),
            resumed: false,
            pending_vt: None,
            devices: Vec::new(),
            auto_outputs: false,
            controls: Default::default(),
            stats_overlay: false,
            stats_csv: None,
            offscreens: HashMap::new(),
            scheduling: Scheduling::default(),
            notified: Default::default(),
            captured: Default::default(),
            wake: Wake::empty(),
        })
    }

    pub(crate) fn is_greeter(&self) -> bool {
        self.clients.greeter
    }

    fn register_wayland(
        &mut self,
        event_loop: &EventLoop<'_, Self>,
        clients: ListeningSocket,
    ) -> Result<()> {
        let handle = event_loop.handle();
        if !self.is_greeter() {
            self.register_management(event_loop)?;
        }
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
                rt.control.dispatch()?;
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

    fn drive(
        &mut self,
        event_loop: &mut EventLoop<'_, Self>,
        output: Option<&mut KmsOutput>,
        duration: Option<Duration>,
        screens: Vec<Screen>,
        mut reload: impl FnMut(&mut W, &mut LiveSettings) -> Result<Reload>,
    ) -> Result<()> {
        let start = Instant::now();
        let end = duration
            .map(|d| start.checked_add(d).ok_or("duration is too long"))
            .transpose()?;

        let mut frames = Frames {
            start,
            kms: output,
            screens,
            gpu: None,
            schedule: demand::Schedule::default(),
            original_schedule: None,
            flip_deadline: None,
            drain_deadline: None,
            pause_deadline: None,
        };
        let x11 = self.clients.x11.is_some();
        let mut watching_appearance = false;
        let mut wake_at = Some(start);
        loop {
            if !watching_appearance && (x11 || self.wm.follows_appearance()) {
                appearance::subscribe(event_loop, x11)?;
                watching_appearance = true;
            }
            event_loop.dispatch(
                wake_at.map(|at| at.saturating_duration_since(Instant::now())),
                self,
            )?;
            let mut sources = std::mem::take(&mut self.wake);
            if let Some(csv) = &mut self.stats_csv {
                if wake_at.is_some_and(|at| Instant::now() >= at) {
                    sources |= Wake::DEADLINE;
                }
                csv.event("wake", sources)?;
            }
            if let Some(error) = self.error.take() {
                return Err(error);
            }
            self.repeat_key(Instant::now())?;
            self.poll_close_holds(Instant::now());

            let session = self.update_session(&mut frames)?;
            self.control.expire_preview(Instant::now());
            self.drain_wayland()?;
            self.publish_management();
            let now = Instant::now();
            self.stop |= end.is_some_and(|until| now >= until);

            // The order is significant. A lock, VT change or disconnect can
            // revoke publication, but cannot release an owned buffer.
            self.retire_frames(&mut frames, now, session, sources)?;
            let active = self.update_outputs(&mut frames, now, session)?;
            if !self.is_greeter() {
                self.apply_settings(&mut frames, &mut reload)?;
            }
            self.collect_temporary_views();
            let stats_deadline = self.update_stats(now);
            if frames.gpu.is_none() {
                self.collect_offscreens();
                self.sync_timing(stats_deadline.is_some())?;
            }
            let animation_deadline = self.wm.expire_animations(now);
            let render_wake = self.compose(&mut frames, active, now)?;
            let ime_deadline = self.control.flush_ime_keys(Instant::now());
            self.control.flush()?;
            if self.stop && !frames.busy() {
                return Ok(());
            }
            let now = Instant::now();
            wake_at = [
                animation_deadline,
                stats_deadline,
                render_wake,
                frames.flip_deadline,
                frames.drain_deadline,
                frames.pause_deadline,
                end.filter(|_| !self.stop),
                self.inputs.iter().filter_map(Input::key_deadline).min(),
                ime_deadline,
                self.control.expire_outputs(now),
                self.control.preview_deadline(),
            ]
            .into_iter()
            .flatten()
            .min();
        }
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
}
