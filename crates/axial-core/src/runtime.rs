use crate::stats::{Damage, Trace, Wake};
use std::{
    collections::HashMap,
    ffi::OsString,
    time::{Duration, Instant},
};

use axial_renderer::{RenderTargetId, Renderer, Rotation, is_device_lost};
use axial_wl::{
    CaptureSource, KmsDevice, KmsOutput, OutputMode, ToplevelRequest, WaylandControl, WlEvent,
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
    reexports::wayland_server::{ListeningSocket, Resource, protocol::wl_surface::WlSurface},
};

use crate::{
    Action, Event, InputDisposition, KeyboardConfig, OutputTransform, Result, WindowId,
    WindowManager,
    desktop::Desktop,
    input::Input,
    output::{TARGETS, allocate},
};

mod appearance;
pub use appearance::Appearance;
mod clients;
mod close;
pub(crate) use close::CloseHold;
mod control;
mod demand;
mod management;
mod notifications;
#[cfg(test)]
mod tests;
mod xwayland;

use clients::Clients;

const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_millis(16);
const MAX_ATTEMPTS: u8 = 3;

#[derive(Default)]
pub struct Options {
    pub rotations: std::collections::BTreeMap<String, OutputTransform>,
    pub output: Option<String>,
    pub secondary: Vec<(String, u32, [i64; 2])>,
    pub hz: Option<u32>,
    pub duration: Option<Duration>,
    pub command: Vec<OsString>,
    pub shell: Vec<OsString>,
    pub shell_helpers: Vec<std::fs::Metadata>,
    pub clipboard_helpers: Vec<std::fs::Metadata>,
    pub headless: Option<[u32; 2]>,
    pub headless_gpu: Option<std::path::PathBuf>,
    pub preallocated_seats: usize,
    pub thumbnail_fps: Option<u8>,
    pub agents: Vec<String>,
    pub stats: bool,
    pub stats_csv: Option<std::path::PathBuf>,
    pub capture: bool,
    pub xwayland: bool,
    pub rd_server: Option<std::net::IpAddr>,
    pub screencopy: bool,
    pub decorations: crate::Decorations,
    pub keyboard: KeyboardConfig,
    pub im_module: Option<OsString>,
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
    size: [u32; 2],
    target: RenderTargetId,
}

struct Screen {
    mode: OutputMode,
    targets: [RenderTargetId; 2],
    flip: Option<Instant>,
    pending_time: Option<axial_renderer::SubmissionTime>,
    flip_lock: Option<smithay::reexports::wayland_server::backend::ObjectId>,
    readback: Option<axial_renderer::Readback>,
    dirty: bool,
    retry: Retry,
}

impl Screen {
    fn new(mode: OutputMode, targets: [RenderTargetId; 2]) -> Self {
        Self {
            mode,
            targets,
            flip: None,
            pending_time: None,
            flip_lock: None,
            readback: None,
            dirty: true,
            retry: Retry::default(),
        }
    }
}

pub struct LiveSettings<'a> {
    control: &'a mut WaylandControl,
    renderer: &'a mut Renderer,
    inputs: &'a mut [Input],
}

impl LiveSettings<'_> {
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
    pub restart: Vec<&'static str>,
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
        let mode = OutputMode {
            width,
            height,
            refresh_millihz: hz * 1000,
        };
        screens.push(Screen::new(mode, TARGETS));
        (
            "Axial-1".to_owned(),
            mode,
            Renderer::new(width, height, options.headless_gpu.as_deref())?,
            None,
        )
    } else {
        let (session, notifier) = LibSeatSession::new()?;
        let udev = UdevBackend::new(session.seat())?;
        let device = KmsDevice::open(&session, &udev, options.output.as_deref(), options.hz)?;
        let (renderer, targets) = allocate(device.info(), options.capture || options.screencopy)?;
        let mode = device.info().mode;
        screens.push(Screen::new(mode, TARGETS));
        let backend = axial_wl::input_backend(&session)?;
        let mut input = backend.context().clone();
        handle.insert_source(notifier, move |event, _, rt| {
            rt.wake |= Wake::SYSTEM;
            rt.process(|rt| match event {
                SessionEvent::PauseSession => {
                    rt.pending_vt = None;
                    input.suspend();
                    rt.reset_input(0)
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
                rt.process(|rt| rt.input_event(event));
            }
        })?;
        handle.insert_source(udev, |event, _, rt| {
            rt.wake |= Wake::SYSTEM;
            rt.devices.push(event)
        })?;
        (
            format!("{}-Viewport", device.info().name),
            mode,
            renderer,
            Some(device.bind(targets)?),
        )
    };
    let (ping, source) = calloop::ping::make_ping()?;
    handle.insert_source(source, |(), _, rt| rt.wake |= Wake::GPU)?;
    renderer.notify_completion(move || ping.ping())?;
    let mut control = WaylandControl::new(&primary, mode, &options.keyboard, options.decorations)?;
    let size = if output.is_some() {
        let state = dirs::state_dir().ok_or("no state directory for physical output positions")?;
        let defaults = options
            .rotations
            .into_iter()
            .map(|(name, transform)| (format!("{name}-Viewport"), transform))
            .collect();
        control.enable_output_management(state.join("axial/outputs.json"), defaults);
        renderer.orient_scanout(TARGETS, scanout_rotation(control.output_transform(0)))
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
        size,
        control,
        input,
        Clients::new(socket, mask, options.im_module),
    )?;
    rt.clients.clipboard_helpers = options.clipboard_helpers;
    if let Some(path) = options.stats_csv {
        rt.stats_csv = Some(Trace::create(&path)?);
    }
    rt.auto_outputs =
        options.output.is_none() && options.secondary.is_empty() && options.hz.is_none();
    if let Some(kms) = output.as_mut() {
        if rt.auto_outputs {
            rt.discover_outputs(kms, &mut screens)?;
        }
        for (name, hz, origin) in &options.secondary {
            rt.add_screen(kms, &mut screens, name, Some(*hz), Some(*origin))?;
        }
    }
    rt.desktop.thumbnail_fps = options.thumbnail_fps;
    rt.register_wayland(&event_loop, clients)?;
    rt.register_controls(
        &event_loop,
        &options.keyboard,
        &options.agents,
        options.preallocated_seats,
        options.capture,
        output.is_none(),
    )?;
    if options.xwayland {
        match xwayland::Satellite::bind() {
            Ok(x11) => {
                for socket in &x11.sockets {
                    handle.insert_source(
                        Generic::new(socket.clone(), Interest::READ, Mode::Edge),
                        |_, _, rt| {
                            if let Err(e) = rt.clients.activate_x11() {
                                eprintln!("axial: starting xwayland-satellite: {e}");
                            }
                            Ok(PostAction::Continue)
                        },
                    )?;
                }
                eprintln!("Axial X11 display {} (on demand)", x11.display);
                rt.clients.x11 = Some(x11);
            }
            Err(e) => eprintln!("axial: X11 disabled: {e}"),
        }
    }
    let drm_token = if let Some(kms) = &output {
        Some(handle.insert_source(
            Generic::new(kms.event_fd()?, Interest::READ, Mode::Level),
            |_, _, rt| {
                rt.drm_ready = true;
                rt.wake |= Wake::DRM;
                Ok(PostAction::Continue)
            },
        )?)
    } else {
        None
    };

    eprintln!(
        "Axial listening on {}. Ctrl+Alt+Esc to exit.",
        rt.clients.display.to_string_lossy()
    );
    // run.sh starts a private bus before bind_auto chooses the Wayland socket.
    // Publish it before the shell or IME can activate the portal backend.
    if std::env::var_os("AXIAL_PRIVATE_BUS").is_some() {
        let mut update = std::process::Command::new("dbus-update-activation-environment");
        update
            .env("WAYLAND_DISPLAY", &rt.clients.display)
            .arg("WAYLAND_DISPLAY");
        if let Some(x11) = &rt.clients.x11 {
            update.env("DISPLAY", &x11.display).arg("DISPLAY");
        }
        let status = update.status()?;
        if !status.success() {
            return Err(
                format!("updating D-Bus activation environment failed with {status}").into(),
            );
        }
    }
    if let Err(error) = rt.clients.connect_input_method(&mut rt.control) {
        eprintln!("axial: cannot connect Fcitx5: {error}");
    }
    if let Some(bind) = options.rd_server
        && let Err(error) = rt.clients.start_rd(bind)
    {
        eprintln!("axial: cannot start RD server: {error}");
    }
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
                rt.stop |= rt.clients.reap()?;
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
        let watch = Inotify::init(InitFlags::IN_NONBLOCK | InitFlags::IN_CLOEXEC)?;
        match watch.add_watch(
            path.parent()
                .ok_or("configuration path has no parent directory")?,
            Watch::IN_CLOSE_WRITE | Watch::IN_MOVED_TO,
        ) {
            Ok(_) => {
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

    let interval = Duration::from_secs_f64(1000. / f64::from(mode.refresh_millihz));
    let result = rt.drive(
        &mut event_loop,
        output.as_mut(),
        options.duration,
        interval,
        &mut screens,
        reload,
    );
    let result = result.and_then(|()| {
        if let Some(csv) = &mut rt.stats_csv {
            csv.finish()?;
        }
        Ok(())
    });
    let (Some(drm_token), Some(output)) = (drm_token, output) else {
        return result;
    };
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
    pub inputs: Vec<Input>,
    clients: Clients,
    notifications: notifications::Notifications,
    window_seats: std::collections::HashMap<WindowId, usize>,
    pub(super) management: management::Management,
    renderer: Renderer,
    pub stop: bool,
    reload: bool,
    error: Option<Box<dyn std::error::Error>>,
    drm_ready: bool,
    resumed: bool,
    pub(super) pending_vt: Option<i32>,
    devices: Vec<UdevEvent>,
    auto_outputs: bool,
    controls: control::Controls,
    wm_focus: Option<WindowId>,
    stats_csv: Option<Trace>,
    offscreens: HashMap<CaptureSource, Offscreen>,
    captures: Vec<(
        std::sync::Weak<()>,
        [u32; 2],
        std::rc::Rc<axial_renderer::DrawSnapshot>,
    )>,
    wake: Wake,
}

impl<W: WindowManager> Runtime<W> {
    fn new(
        mut wm: W,
        mut renderer: Renderer,
        size: [u32; 2],
        mut control: WaylandControl,
        input: Input,
        clients: Clients,
    ) -> Result<Self> {
        control.enable_dmabuf(renderer.dmabuf_formats(), renderer.dmabuf_device())?;
        for source in wm.shaders() {
            renderer.register_shader(source)?;
        }
        wm.set_viewport(
            0,
            axial_management::Rect::new([0; 2], size).ok_or("empty initial viewport")?,
        );
        Ok(Self {
            desktop: Desktop::new(
                control.primary_output_name(),
                size,
                &renderer,
                wm.label_style(),
            )?,
            wm,
            control,
            inputs: vec![input],
            clients,
            notifications: Default::default(),
            window_seats: Default::default(),
            management: Default::default(),
            renderer,
            stop: false,
            reload: false,
            error: None,
            drm_ready: false,
            resumed: false,
            pending_vt: None,
            devices: Vec::new(),
            auto_outputs: false,
            controls: Default::default(),
            wm_focus: None,
            stats_csv: None,
            offscreens: HashMap::new(),
            captures: Vec::new(),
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
                        rt.management.changed = true;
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
                rt.management.changed = true;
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
        target: RenderTargetId,
        items: &[axial_renderer::DrawItem],
        time: f32,
        gpu_copy: Option<&(bool, std::sync::Arc<axial_wl::DmabufContent>)>,
        capture: Option<(CaptureSource, bool)>,
    ) -> Result<()> {
        let Some((source, local)) = capture else {
            return self.renderer.render(target, items, time);
        };
        let token = std::sync::Arc::new(());
        self.captures.retain(|(id, ..)| id.strong_count() != 0);
        let region =
            self.control
                .copy_region(source, gpu_copy.is_some(), &token, |previous, size| {
                    let Some((_, _, snapshot)) = self.captures.iter().find(|(key, extent, _)| {
                        key.as_ptr() == std::sync::Arc::as_ptr(previous) && size == *extent
                    }) else {
                        return Some([0, 0, size[0], size[1]]);
                    };
                    self.renderer.capture_damage(target, items, snapshot)
                });
        if let Some((_, dst)) = gpu_copy {
            let imported = &self.desktop.imports[&dst.dmabuf.weak()];
            self.renderer.render_to_dmabuf(
                target,
                items,
                time,
                imported.attach(dst.clone(), false, None),
                region.expect("GPU copy has a destination"),
            )?;
        } else {
            self.renderer
                .read_region(target, items, time, if local { None } else { region })?;
        }
        if std::sync::Arc::strong_count(&token) > 1
            && let Some((extent, snapshot)) = self.renderer.capture_snapshot(target)
        {
            self.captures
                .push((std::sync::Arc::downgrade(&token), extent, snapshot));
        }
        Ok(())
    }

    fn capture_window(
        &mut self,
        id: u64,
        now: Instant,
        time: f32,
        callbacks: &demand::Callbacks,
    ) -> Result<bool> {
        let source = CaptureSource::Window(id);
        let gpu = self.control.begin_gpu_copy(source);
        let cursor = match &gpu {
            Some((cursor, _)) => *cursor,
            None => {
                let cursor = self
                    .control
                    .screencopy_cursor(source)
                    .expect("window capture requires an available screencopy cursor");
                self.control.begin_screencopy(source, cursor);
                cursor
            }
        };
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
            self.submit_image(
                target,
                &list.items,
                time,
                gpu.as_ref(),
                Some((source, false)),
            )?;
            self.control
                .begin_window_frame(&list.visible, &callbacks.physical);
            Ok(())
        })();
        match submit {
            Ok(()) => Ok(true),
            Err(e) if is_device_lost(e.as_ref()) => Err(e),
            Err(e) => {
                if gpu.is_some() {
                    self.control.finish_gpu_copy(None);
                } else {
                    self.control.finish_screencopy(0, None, Duration::ZERO);
                }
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
        let region = frame.region;
        let result = self.renderer.with_readback(frame, |id, pixels| {
            self.control.finish_screencopy(
                output,
                timestamp.map(|_| (region, pixels)),
                timestamp.unwrap_or_default(),
            );
            self.controls.local_readback(output, id, pixels)
        });
        match result {
            Ok(Some(local)) => self.controls.complete(output, Ok(local)),
            Ok(None) => Ok(()),
            Err(e) => {
                self.control.finish_screencopy(output, None, Duration::ZERO);
                self.controls.complete(output, Err(e))
            }
        }
    }

    fn discover_outputs(&mut self, kms: &mut KmsOutput, screens: &mut Vec<Screen>) -> Result<()> {
        for name in kms.other_connectors()? {
            if let Err(e) = self.add_screen(kms, screens, &name, None, None) {
                if is_device_lost(e.as_ref()) {
                    return Err(e);
                }
                eprintln!("axial: skipping unavailable {name}: {e}");
            }
        }
        Ok(())
    }

    fn add_screen(
        &mut self,
        kms: &mut KmsOutput,
        screens: &mut Vec<Screen>,
        name: &str,
        hz: Option<u32>,
        origin: Option<[i64; 2]>,
    ) -> Result<()> {
        let label = format!("{name}-Viewport");
        if self.desktop.viewport_id(&label).is_some() {
            return Err(format!("viewport {label} already exists").into());
        }
        let rotation = scanout_rotation(self.control.initial_transform(&label));
        let origin = origin.unwrap_or_else(|| {
            let x = self
                .desktop
                .outputs
                .iter()
                .map(|o| i64::from(self.desktop.views[&o.viewport].size[0]))
                .sum();
            [x, 0]
        });
        let modifiers = self.renderer.scanout_modifiers().to_vec();
        let (mode, ids, view, rect) = kms.add_output(name, hz, &modifiers, |info, targets| {
            use crate::output::export;
            let ids = self
                .renderer
                .add_scanout([export(&targets[0])?, export(&targets[1])?])?;
            let [width, height] = self.renderer.orient_scanout(ids, rotation);
            let mode = info.mode;
            let result = (|| {
                let view = crate::desktop::Viewport::new(
                    &self.renderer,
                    label,
                    [width, height],
                    self.wm.label_style(),
                )?;
                let rect = axial_management::Rect::new(origin, [width, height])
                    .ok_or("viewport outside World")?;
                self.control.add_output(&view.name, mode)?;
                Ok((mode, ids, view, rect))
            })();
            if result.is_err() {
                self.renderer.discard_new_scanout(ids);
            }
            result
        })?;
        eprintln!(
            "{name}: {}×{} at {:.3} Hz",
            mode.width,
            mode.height,
            f64::from(mode.refresh_millihz) / 1000.
        );
        let viewport = self.desktop.insert_viewport(view);
        self.wm.set_viewport(viewport, rect);
        self.desktop.outputs.push(crate::desktop::DisplayBinding {
            viewport,
            connected: true,
        });
        screens.push(Screen::new(mode, ids));
        Ok(())
    }

    fn resize_output(&mut self, i: usize, size: [u32; 2], time: u32) -> Result<()> {
        let id = self.desktop.outputs[i].viewport;
        let view = self
            .desktop
            .views
            .get_mut(&id)
            .expect("output viewport exists");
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

    fn drive(
        &mut self,
        event_loop: &mut EventLoop<'_, Self>,
        mut output: Option<&mut KmsOutput>,
        duration: Option<Duration>,
        interval: Duration,
        screens: &mut Vec<Screen>,
        mut reload: impl FnMut(&mut W, &mut LiveSettings) -> Result<Reload>,
    ) -> Result<()> {
        let start = Instant::now();
        let end = duration
            .map(|d| start.checked_add(d).ok_or("duration is too long"))
            .transpose()?;
        let modifiers = self.renderer.scanout_modifiers().to_vec();
        let mut gpu_deadline = None;
        let mut measuring: Option<(usize, Duration, Duration, Damage)> = None;
        let mut submitted_lock = None;
        let mut pause_deadline = None;
        let mut next_screen = 0;
        let mut next_frame = start;
        let mut last_offscreen = false;
        let mut last_window = false;
        let mut capture_output = None;
        let mut last_view = 0;

        let mut watching_appearance = false;
        let mut timeout = Some(Duration::ZERO);
        loop {
            if !watching_appearance && self.wm.follows_appearance() {
                appearance::subscribe(event_loop)?;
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
                if std::mem::take(&mut self.resumed) {
                    kms.resume().map_err(|e| format!("VT resume failed: {e}"))?;
                    self.desktop.dirty |= Damage::OUTPUT;
                    for screen in screens.iter_mut() {
                        for target in screen.targets {
                            self.renderer.invalidate(target);
                        }
                        screen.dirty = true;
                        screen.flip = screen.flip.map(|_| Instant::now() + FRAME_TIMEOUT);
                        screen.retry = Retry::default();
                    }
                }
                if !self.devices.is_empty() {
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

            if std::mem::take(&mut self.drm_ready)
                && let Some(kms) = output.as_deref_mut()
            {
                for (index, timestamp, sequence) in kms.receive_page_flips()? {
                    if let Some(submission) = screens[index].pending_time.take() {
                        let id = self.desktop.outputs[index].viewport;
                        if let Some(csv) = &mut self.stats_csv {
                            csv.flip(id, submission.frame_id, timestamp)?;
                        }
                        self.desktop
                            .views
                            .get_mut(&id)
                            .expect("output viewport remains registered while recording page flips")
                            .stats
                            .as_mut()
                            .expect(
                                "output statistics are enabled when a timed submission is pending",
                            )
                            .flip(submission, timestamp);
                    }
                    self.control.covered(index, screens[index].flip_lock.take());
                    self.control.finish_flip(index, timestamp, sequence);
                    if let Some(result) = screens[index].readback.take() {
                        self.complete_capture(index, result, Some(timestamp))?;
                    }
                    screens[index].flip = None;
                    screens[index].retry = Retry::default();
                }
            }
            if sources.contains(Wake::GPU)
                && let Some(completed) = self.renderer.poll_completion()?
            {
                gpu_deadline = None;
                let id = completed.target;
                if let Some(csv) = &mut self.stats_csv {
                    csv.complete(
                        self.renderer.timing().expect("CSV enables timing").frame_id,
                        completed.gpu_time,
                    )?;
                }
                if let Some((view, layout, draw, reasons)) = measuring.take()
                    && let Some(stats) = self
                        .desktop
                        .views
                        .get_mut(&view)
                        .and_then(|v| v.stats.as_mut())
                {
                    let timing = self
                        .renderer
                        .timing()
                        .expect("renderer timing is enabled while frame statistics are collected");
                    stats.complete(timing, completed.gpu_time, layout, draw, reasons);
                }
                if !id.is_offscreen()
                    && let Some(kms) = output.as_deref_mut()
                {
                    let index = screens
                        .iter()
                        .position(|s| s.targets.contains(&id))
                        .ok_or("unknown scanout target")?;
                    let screen = &mut screens[index];
                    let stats = &mut self
                        .desktop
                        .views
                        .get_mut(&self.desktop.outputs[index].viewport)
                        .expect(
                            "scanout viewport remains registered for the completed render target",
                        )
                        .stats;
                    if !active || self.pending_vt.is_some() || !kms.connected(index) {
                        if let Some(stats) = stats {
                            stats.discarded += 1;
                        }
                        self.control.finish_frame(index, None);
                        if let Some(result) = completed.readback {
                            self.complete_capture(index, result, None)?;
                        }
                    } else {
                        match kms.present(index, usize::from(id == screen.targets[1])) {
                            Ok(()) => {
                                screen.pending_time = self.renderer.timing();
                                screen.flip_lock = submitted_lock.take();
                                self.control.queue_flip(index);
                                screen.readback = completed.readback;
                                screen.flip = Some(now + FRAME_TIMEOUT);
                            }
                            Err(error) => {
                                if let Some(stats) = stats {
                                    stats.discarded += 1;
                                }
                                self.control.finish_frame(index, None);
                                if let Some(result) = completed.readback {
                                    self.complete_capture(index, result, None)?;
                                }
                                screen.dirty = true;
                                // Permission can be revoked just before libseat reports pause.
                                if !matches!(
                                    Errno::from_raw(error.raw_os_error().unwrap_or(0)),
                                    Errno::EBUSY | Errno::EAGAIN | Errno::EACCES | Errno::EPERM
                                ) {
                                    kms.refresh_connector(index)?;
                                    if kms.connected(index) {
                                        return Err(
                                            format!("atomic KMS commit failed on output {index} ({}x{}): {error}", screen.mode.width, screen.mode.height).into()
                                        );
                                    }
                                }
                                screen.retry.failed(error.into())?;
                            }
                        }
                    }
                } else {
                    self.finish_offscreen(capture_output.take(), completed.readback)?;
                    if output.is_none() && !id.is_offscreen() {
                        self.control.covered(0, submitted_lock.take());
                    }
                }
            }
            if gpu_deadline.is_some_and(|at| now >= at) {
                return Err("GPU completion timed out, refusing to reuse the target".into());
            }
            if active && let Some(kms) = output.as_deref_mut() {
                for (i, screen) in screens.iter_mut().enumerate() {
                    if screen.flip.is_some_and(|at| now >= at) {
                        kms.refresh_connector(i)?;
                        if kms.connected(i) {
                            return Err(format!(
                                "KMS page flip timed out on output {i}, refusing to reuse the target"
                            ).into());
                        }
                        // Keep the scanout queued until a real flip arrives.
                        screen.flip = None;
                        eprintln!("axial: output {i} disconnected with an outstanding flip");
                        if let Some(result) = screen.readback.take() {
                            self.complete_capture(i, result, None)?;
                        }
                    }
                    if !kms.connected(i) && self.desktop.outputs[i].connected {
                        self.control.disconnect_output(i);
                        self.desktop.outputs[i].connected = false;
                        self.drain_wayland()?;
                        screen.retry = Retry::default();
                    }
                    if gpu_deadline.is_none() && !kms.connected(i) {
                        let change = kms.reconfigure(i, &modifiers, |info, targets| {
                            use crate::output::export;
                            let size = self.renderer.replace_scanout(
                                screen.targets,
                                [export(&targets[0])?, export(&targets[1])?],
                            )?;
                            Ok((info.mode, size))
                        });
                        match change {
                            Ok(Some((mode, size))) => {
                                screen.mode = mode;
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
                    if kms.connected(i) && !self.desktop.outputs[i].connected {
                        self.control.reconnect_output(i, screen.mode)?;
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
                if !self.desktop.outputs[self.desktop.active_output()].connected
                    && !self.control.pointer_is_grabbed()
                    && let Some(id) = self
                        .desktop
                        .outputs
                        .iter()
                        .find(|o| o.connected)
                        .map(|o| o.viewport)
                    && self.wm.can_switch_viewport()
                {
                    self.desktop.active = id;
                    self.switched_output()?;
                    self.motion(
                        self.desktop.pointer,
                        None,
                        start.elapsed().as_millis() as u32,
                    )?;
                }
            }
            let flip_deadline = if active {
                screens.iter().filter_map(|s| s.flip).min()
            } else {
                None
            };

            // Quiesce physical presentation before libseat can revoke DRM master.
            // Keep dispatching until submitted flips really retire.
            if active
                && !self.stop
                && gpu_deadline.is_none()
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
            if gpu_deadline.is_none() {
                self.control.confirm_lock();
            }
            // A completed submission no longer references the old shader set.
            if self.reload && gpu_deadline.is_none() && self.inputs.iter().all(Input::idle) {
                self.reload = false;
                let result = reload(
                    &mut self.wm,
                    &mut LiveSettings {
                        control: &mut self.control,
                        renderer: &mut self.renderer,
                        inputs: &mut self.inputs,
                    },
                );
                if let Ok(update) = &result
                    && !update.changed.is_empty()
                {
                    self.captures.clear();
                    self.refresh_labels()?;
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
            if gpu_deadline.is_none() {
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
            let callbacks = self.callbacks(screens, now, preview_interval, active);
            let capture_requested = |i: usize| {
                self.controls.pending(self.desktop.outputs[i].viewport)
                    || self.control.screencopy_cursor(CaptureSource::Physical(i)) == Some(true)
            };
            let wants_primary = screens[0].dirty || capture_requested(0);
            let due = (next_screen..screens.len())
                .chain(0..next_screen)
                .find(|&i| {
                    let screen = &mut screens[i];
                    active
                        && self.pending_vt.is_none()
                        && screen.flip.is_none()
                        && screen.retry.ready(now)
                        && (output.is_some() || now >= next_frame)
                        && output
                            .as_ref()
                            .is_none_or(|kms| kms.available_target(i).is_some())
                        && (capture_requested(i)
                            || (self.desktop.outputs[i].connected && screen.dirty))
                });
            let screen_id = due.unwrap_or(0);
            let views = &self.desktop.views;
            let pending_view = views
                .range(last_view + 1..)
                .chain(views.range(..=last_view))
                .map(|(&id, _)| id)
                .find(|&id| {
                    let source = self.desktop.capture_source(id);
                    self.control.gpu_copy_pending(source)
                        || match source {
                            CaptureSource::Physical(i) => {
                                active
                                    && self.pending_vt.is_none()
                                    && screens[i].readback.is_none()
                                    && self.control.screencopy_cursor(source) == Some(false)
                            }
                            _ => {
                                screens[0].readback.is_none()
                                    && (self.controls.pending(id)
                                        || self.control.screencopy_cursor(source).is_some())
                            }
                        }
                });
            // Cursor-free copies must not change the physical scanout.
            // A primary readback owns the capture recipients until its page flip.
            let window = self.control.pending_window(screens[0].readback.is_none());
            let offscreen_due =
                (pending_view.is_some() || window.is_some()) && (due.is_none() || !last_offscreen);
            let can_submit = !self.stop && gpu_deadline.is_none();
            if can_submit
                && offscreen_due
                && let Some(id) = window
                && (!last_window || pending_view.is_none())
            {
                if self.capture_window(id, now, start.elapsed().as_secs_f32(), &callbacks)? {
                    if let Some(csv) = &mut self.stats_csv {
                        csv.submit(
                            format_args!("window-{id}"),
                            self.renderer.timing().expect("CSV enables timing"),
                            None,
                            Damage::CAPTURE,
                        )?;
                    }
                    gpu_deadline = Some(Instant::now() + FRAME_TIMEOUT);
                }
                last_offscreen = true;
                last_window = true;
            } else if can_submit && (due.is_some() || offscreen_due) {
                let viewport = if offscreen_due {
                    pending_view.expect("virtual output is due only when a pending viewport exists")
                } else {
                    self.desktop.outputs[screen_id].viewport
                };
                let source = self.desktop.capture_source(viewport);
                let physical_copy = match source {
                    CaptureSource::Physical(i) if offscreen_due => Some(i),
                    _ => None,
                };
                let output_id = if offscreen_due {
                    physical_copy.unwrap_or(0)
                } else {
                    screen_id
                };
                let gpu_copy = offscreen_due
                    .then(|| self.control.begin_gpu_copy(source))
                    .flatten();
                let cursor = !offscreen_due
                    || gpu_copy
                        .as_ref()
                        .map(|(cursor, _)| *cursor)
                        .or_else(|| self.control.screencopy_cursor(source))
                        .unwrap_or(true);
                let target = if offscreen_due {
                    self.offscreen_target(source, self.desktop.views[&viewport].size)
                } else {
                    let index = match output.as_ref() {
                        Some(kms) => kms
                            .available_target(screen_id)
                            .ok_or("no free scanout after flip")?,
                        None => 0,
                    };
                    Ok(screens[screen_id].targets[index])
                };
                let plan = plans
                    .entry(viewport)
                    .or_insert_with(|| self.prepare(viewport, now));
                let layout = &plan.layout;
                let layout_time = plan.layout_time;
                let locked = self.control.locked() && matches!(source, CaptureSource::Physical(_));
                if !locked && viewport == self.desktop.active && !offscreen_due {
                    self.refresh_pointer(layout)?;
                    self.drain_wayland()?;
                }
                let (mut list, draw_time) = if let Some((_, list, elapsed)) =
                    plan.draw.take().filter(|(with_cursor, _, _)| {
                        !locked && *with_cursor == cursor && self.desktop.dirty.is_empty()
                    }) {
                    (list, elapsed)
                } else {
                    let start = self.renderer.timing().map(|_| Instant::now());
                    let list = if locked {
                        self.desktop
                            .draw_lock(screen_id, self.control.lock_surface(screen_id))
                    } else {
                        self.draw_viewport(layout, viewport, cursor, now)?
                    };
                    (list, start.map(|s| s.elapsed()))
                };
                let animate = list.next_frame;
                let scene_len = list.items.len();
                let view = &self.desktop.views[&viewport];
                if !locked
                    && self.stats_csv.is_none()
                    && let Some(stats) = &view.stats
                {
                    let hz = self
                        .desktop
                        .output_for(viewport)
                        .map(|i| screens[i].mode.refresh_millihz);
                    list.items
                        .push(stats.overlay(&self.renderer, viewport, view.size, hz)?);
                }
                let time = start.elapsed().as_secs_f32();
                let local = physical_copy.is_none()
                    && gpu_copy.is_none()
                    && cursor
                    && self.controls.begin_capture(
                        viewport,
                        output_id,
                        self.desktop.views[&viewport].size,
                    );
                let capture =
                    gpu_copy.is_none() && (self.control.begin_screencopy(source, cursor) || local);
                let camera = (!locked).then_some(layout.render_camera);
                let submission = target.and_then(|target| {
                    if locked || self.desktop.views[&viewport].scene.camera != camera {
                        self.renderer.invalidate(target);
                    }
                    self.submit_image(
                        target,
                        &list.items,
                        time,
                        gpu_copy.as_ref(),
                        (capture || gpu_copy.is_some()).then_some((source, local)),
                    )
                });
                match submission {
                    Ok(()) => {
                        submitted_lock = self.control.lock_id();
                        let view = self
                            .desktop
                            .views
                            .get_mut(&viewport)
                            .expect("rendered viewport remains registered during submission");
                        capture_output = physical_copy;
                        let mut reasons = view.reasons;
                        if capture || gpu_copy.is_some() {
                            reasons |= Damage::CAPTURE;
                        }
                        if physical_copy.is_none() {
                            list.items.truncate(scene_len);
                            view.scene.remember(&list);
                            view.scene.camera = camera;
                            view.scene.cursorless = !cursor;
                            view.reasons = if animate {
                                Damage::ANIMATION
                            } else {
                                Damage::empty()
                            };
                        }
                        if let Some(stats) = &mut view.stats {
                            if self.control.callbacks_requested(&list.visible)
                                || self.control.callbacks_requested(&list.previews)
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
                            measuring = Some((
                                viewport,
                                layout_time.expect("frame statistics have a layout duration"),
                                draw_time.expect("frame statistics have a draw duration"),
                                reasons,
                            ));
                        }
                        last_offscreen = offscreen_due;
                        if animate {
                            self.control.damage_captures(Some(source));
                        }
                        if offscreen_due {
                            last_window = false;
                            last_view = viewport;
                            if let CaptureSource::Virtual(id) = source {
                                self.control.begin_virtual_frame(
                                    id,
                                    list.visible,
                                    &list.previews,
                                    &callbacks.physical,
                                    &callbacks.due,
                                );
                            }
                        } else {
                            self.control.begin_frame(screen_id, list.visible);
                            self.control
                                .begin_previews(screen_id, &list.previews, &callbacks.due);
                            screens[screen_id].dirty = animate;
                            next_screen = (screen_id + 1) % screens.len();
                            next_frame = now + interval;
                        }
                        gpu_deadline = Some(Instant::now() + FRAME_TIMEOUT);
                    }
                    Err(e) if gpu_copy.is_some() && !is_device_lost(e.as_ref()) => {
                        eprintln!("axial: failed to copy into DMA-BUF: {e}");
                        self.control.finish_gpu_copy(None);
                    }
                    Err(e) if capture => {
                        self.control
                            .finish_screencopy(output_id, None, Duration::ZERO);
                        if local {
                            self.controls.complete(output_id, Err(e))?;
                        } else if is_device_lost(e.as_ref()) {
                            return Err(e);
                        } else {
                            screens[output_id].retry.failed(e)?;
                        }
                    }
                    Err(e) if is_device_lost(e.as_ref()) => return Err(e),
                    Err(e) => {
                        screens[screen_id].dirty = true;
                        screens[screen_id].retry.failed(e)?;
                    }
                }
            }
            let idle = self
                .control
                .idle_deadline(now, self.idle_inhibited(now, &plans)?);
            self.control.flush()?;
            let now = Instant::now();
            let end = end.filter(|_| !self.stop);
            let wake = if gpu_deadline.is_none() && !self.stop {
                if offscreen_due || due.is_some() {
                    Some(now)
                } else if wants_primary && output.is_none() && screens[0].retry.after.is_none() {
                    Some(next_frame)
                } else {
                    None
                }
            } else {
                None
            };
            if self.stop && gpu_deadline.is_none() && flip_deadline.is_none() {
                return Ok(());
            }
            timeout = [
                animation_deadline,
                gpu_deadline,
                flip_deadline,
                pause_deadline,
                screens
                    .iter()
                    .filter_map(|s| s.retry.after)
                    .filter(|_| active)
                    .min(),
                end,
                self.inputs.iter().filter_map(Input::key_deadline).min(),
                callbacks.wake,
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
                let parent = top.parent()?;
                focused(&parent)
                    .or_else(|| self.window_seats.get(&self.desktop.id(&parent)?).copied())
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
            let source = match &event {
                WlEvent::ActivationRequested(name, _) | WlEvent::DragRequest(name, ..) => {
                    Some(name.as_str())
                }
                _ => None,
            };
            let Some(seat) = self.assigned_seat(source.unwrap_or("seat0")) else {
                continue;
            };
            let update = match event {
                WlEvent::SystemBell => {
                    self.clients.ring();
                    None
                }
                WlEvent::LockChanged => {
                    self.lock_changed()?;
                    layers_changed = true;
                    None
                }
                WlEvent::ToplevelCreated(top) if top.wl_surface().is_alive() => {
                    let seat = top
                        .wl_surface()
                        .client()
                        .and_then(|c| c.get_credentials(&self.control.display_handle()).ok())
                        .and_then(|c| self.clients.process_seat(c.pid as u32, &self.control));
                    let seat = self.control.launch_seat(seat).unwrap_or(0);
                    let window = self.desktop.create(top)?;
                    self.window_seats.insert(window, seat);
                    Some(Event::WindowCreated(window))
                }
                WlEvent::ToplevelCreated(_) => None,
                WlEvent::InitialConfigure(top) => {
                    initial.push(top);
                    None
                }
                WlEvent::ToplevelDestroyed(top) => {
                    let Some(window) = id(top.wl_surface()) else {
                        continue;
                    };
                    self.window_seats.remove(&window);
                    self.management.forget(window.get());
                    self.desktop.windows.remove(&window);
                    self.desktop.dirty |= Damage::WM;
                    Some(Event::WindowDestroyed(window))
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
                    None
                }
                WlEvent::Popup(request) => {
                    popups.push(request);
                    None
                }
                WlEvent::LayersChanged => {
                    layers_changed = true;
                    self.desktop.dirty |= Damage::SURFACE;
                    None
                }
                WlEvent::SurfaceCommitted(commit) => {
                    self.desktop
                        .commit(&self.renderer, &mut self.control, commit)?
                }
                WlEvent::SurfaceDestroyed(surface) => {
                    self.desktop.destroy_surface(&surface);
                    self.controls.surface_destroyed(&surface);
                    None
                }
                WlEvent::ConfigureAck(surface) => id(&surface).map(Event::ConfigureAck),
                WlEvent::ActivationRequested(_, surface) => {
                    let Some(window) = id(&surface) else { continue };
                    // Before first map, an activation identifies the launch seat.
                    // Do not move that seat's camera to an unplaced window.
                    if !self.desktop.surfaces.contains_key(&surface)
                        || updates
                            .iter()
                            .any(|(_, e)| matches!(e, Event::WindowMapped(id) if *id == window))
                    {
                        self.window_seats.insert(window, seat);
                        None
                    } else {
                        Some(Event::WindowActivateRequested(window))
                    }
                }
                WlEvent::CursorImageChanged(seat, image) => {
                    if let smithay::input::pointer::CursorImageStatus::Named(icon) = &image {
                        self.desktop.load_cursor(&self.renderer, *icon)?;
                    }
                    if seat != "seat0" {
                        self.controls.cursor(&seat, image);
                        self.desktop.dirty |= Damage::CURSOR;
                        continue;
                    }
                    self.desktop.cursor = image;
                    self.desktop.dirty |= Damage::CURSOR;
                    None
                }
                WlEvent::TreeChanged => {
                    self.desktop.dirty |= Damage::SURFACE;
                    None
                }
                WlEvent::DragRequest(_, top, button, pointer, edges) => {
                    id(top.wl_surface()).map(|window| Event::WindowDragRequest {
                        window,
                        button,
                        pointer,
                        edges,
                    })
                }
                WlEvent::ToplevelRequest(top, request) => {
                    id(top.wl_surface()).map(|window| Event::WindowRequest(window, request))
                }
            };
            if let Some(update) = update {
                updates.push((seat, update));
            }
        }
        if layers_changed {
            for (&viewport, view) in &mut self.desktop.views {
                let output = self
                    .desktop
                    .outputs
                    .iter()
                    .position(|o| o.viewport == viewport);
                let layers = self.control.mapped_layers(viewport, output);
                view.layer_seats.clear();
                for (layer, _) in &layers {
                    let root = layer.wl_surface();
                    if let Some(owner) = self.management.layer_owner(root, &self.control) {
                        view.layer_seats.insert(root.clone(), owner);
                    }
                }
                view.layer_placements = layers;
            }
        }
        // The view passed to WM includes every applied member of a synchronized tree.
        let mut refresh_agents = layers_changed;
        for (mut seat, event) in updates {
            if let Event::WindowCreated(id)
            | Event::WindowMapped(id)
            | Event::WindowRequest(
                id,
                ToplevelRequest::Maximized(_) | ToplevelRequest::Fullscreen(_),
            ) = event
            {
                if !self.desktop.windows.contains_key(&id) {
                    continue;
                }
                seat = self.window_seat(id);
                if matches!(event, Event::WindowMapped(_)) {
                    self.window_seats.insert(id, seat);
                }
            }
            if seat != 0 {
                self.control.select_seat(seat);
            }
            if self.current(event) {
                refresh_agents |=
                    matches!(event, Event::WindowDestroyed(_) | Event::WindowUnmapped(_));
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
            let current = self.control.keyboard_focus();
            if self.desktop.active_view().exclusive_layer(0).is_some()
                || !current
                    .as_ref()
                    .is_some_and(|surface| self.desktop.active_view().focusable_layer(surface))
            {
                self.focus(self.wm_focus)?;
            }
        }
        if refresh_agents {
            self.refresh_agent_focus();
        }
        if self.control.locked() && self.control.selected_seat() == 0 {
            self.lock_focus();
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
            | Event::ConfigureAck(w)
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
        let mut desktop = self.desktop.view_for(&self.control, self.input_target().0);
        if matches!(event, Event::WindowDestroyed(_) | Event::WindowUnmapped(_)) {
            // The surface may already be gone by the time the WM sees the event.
            desktop.focused_window = self.wm_focus;
        }
        let response = self.wm.update(&desktop, event);
        self.actions(response.actions)?;
        Ok(response.input)
    }

    fn actions(&mut self, actions: Vec<Action>) -> Result<()> {
        self.management.changed |= !actions.is_empty();
        for action in actions {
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
                Action::HoldClose(id) => {
                    let seat = self.control.selected_seat();
                    self.inputs[seat].arm_close(id);
                }
                Action::Redraw => self.desktop.dirty |= Damage::WM,
            }
        }
        Ok(())
    }

    pub(super) fn switched_output(&mut self) -> Result<()> {
        self.focus(self.wm_focus)
    }

    fn focus(&mut self, id: Option<WindowId>) -> Result<()> {
        if self.control.keyboard_is_grabbed() {
            return Ok(());
        }
        let seat = self.control.selected_seat();
        if seat == 0 {
            self.wm_focus = id;
        }
        let next = id.map(|id| self.desktop.toplevel(id)).transpose()?;
        if next.is_some_and(|top| !self.desktop.surfaces.contains_key(top.wl_surface())) {
            return Err("WM tried to focus an unmapped window".into());
        }
        let target = next.map(|top| top.wl_surface().clone());
        if let Some(id) = id {
            self.window_seats.insert(id, seat);
            self.management.focused(seat, id.get());
        }
        self.remember_focus(target.clone());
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
