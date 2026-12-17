use crate::{grab::Grab, input::Input};
use anyhow::{Context, Result, bail};
use axial_rd_protocol::{Control, Reply, receive, send, video};
use axial_rd_video::Presenter;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{DeviceEvent, DeviceId, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    monitor::MonitorHandle,
    platform::run_on_demand::EventLoopExtRunOnDemand,
    window::{CursorGrabMode, Fullscreen, Window, WindowId},
};

#[derive(Clone, Default)]
struct Latest {
    id: u64,
    frame: Arc<[u8]>,
    size: [u32; 2],
}

pub(crate) enum ViewerEvent {
    Error(anyhow::Error),
    #[cfg(windows)]
    KeyboardReady,
}

pub struct Display {
    events: EventLoop<ViewerEvent>,
    monitor: MonitorHandle,
}

impl Display {
    // Open needs the dimensions before we can create the viewer. Ask winit
    // for the monitor without creating a temporary window or a second loop.
    pub fn detect() -> Result<Self> {
        #[derive(Default)]
        struct Detect(Option<MonitorHandle>);
        impl ApplicationHandler<ViewerEvent> for Detect {
            fn resumed(&mut self, events: &ActiveEventLoop) {
                self.0 = events
                    .primary_monitor()
                    .or_else(|| events.available_monitors().next());
                events.exit();
            }
            fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
        }
        let mut events = EventLoop::with_user_event().build()?;
        let mut detect = Detect::default();
        events.run_app_on_demand(&mut detect)?;
        Ok(Self {
            events,
            monitor: detect
                .0
                .context("cannot detect a monitor, specify --size WIDTHxHEIGHT")?,
        })
    }

    pub fn size(&self) -> Result<[u32; 2]> {
        let size = self.monitor.size();
        let extent = [size.width & !1, size.height & !1];
        axial_rd_video::validate_extent(extent)
            .context("display size unsupported, specify a smaller --size WIDTHxHEIGHT")?;
        Ok(extent)
    }
}

struct Viewer {
    monitor: Option<MonitorHandle>,
    keyboard: Option<Grab>,
    focused: bool,
    interactive: bool,
    window: Option<Arc<Window>>,
    source: [u32; 2],
    input: Input,
    tx: mpsc::Sender<Control>,
    video: watch::Sender<Latest>,
    proxy: winit::event_loop::EventLoopProxy<ViewerEvent>,
    error: Option<anyhow::Error>,
    stats: Option<InputStats>,
}

struct InputStats {
    start: Instant,
    next: Instant,
    count: u64,
    keyboard: u64,
    keyboard_received: u64,
    keyboard_down: u64,
}

impl InputStats {
    fn sample(&mut self, tx: &mpsc::Sender<Control>, key: Option<bool>) {
        self.keyboard += u64::from(key.is_some());
        self.keyboard_down += u64::from(key == Some(true));
        self.count += 1;
        let now = Instant::now();
        if now >= self.next || (key.is_some() && self.keyboard == 1) {
            // The server processes each preceding input through the Seat before replying.
            let token = now.duration_since(self.start).as_micros() as u64;
            let queued = tx.max_capacity() - tx.capacity();
            if tx.try_send(Control::Ping(token)).is_ok() {
                eprintln!(
                    "input {token} queued={queued} total={} keyboard={} keyboard_received={} keyboard_down={}",
                    self.count, self.keyboard, self.keyboard_received, self.keyboard_down
                );
                self.next = now + Duration::from_secs(1);
            }
        }
    }
}

impl Viewer {
    fn send_input(&mut self, events: &ActiveEventLoop, msg: Control) {
        if !self.interactive {
            return;
        }
        let key = match msg {
            Control::Key { pressed, .. } => Some(pressed),
            _ => None,
        };
        if self.tx.try_send(msg).is_err() {
            self.fail(events, anyhow::anyhow!("input connection stalled"));
        } else if let Some(stats) = &mut self.stats {
            stats.sample(&self.tx, key);
        }
    }

    fn fail(&mut self, events: &ActiveEventLoop, error: anyhow::Error) {
        self.error.get_or_insert(error);
        events.exit();
    }

    fn key(&mut self, events: &ActiveEventLoop, code: Option<u16>, transitions: &[bool]) {
        if let Some(stats) = &mut self.stats {
            stats.keyboard_received += 1;
        }
        let Some(code) = code else {
            if self.stats.is_some() && transitions.first() == Some(&true) {
                eprintln!("keyboard: unmapped key suppressed locally");
            }
            return;
        };
        for &pressed in transitions {
            if self.input.escape(code, pressed) {
                self.focus(events, false);
                let window = self
                    .window
                    .as_ref()
                    .expect("keyboard capture requires a viewer window");
                window.set_fullscreen(None);
                window.set_minimized(true);
                return;
            } else if let Some(msg) = self.input.key(code, pressed) {
                self.send_input(events, msg);
            }
        }
    }

    fn focus(&mut self, events: &ActiveEventLoop, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        let window = self
            .window
            .as_ref()
            .expect("focus events follow window creation");
        if focused && window.fullscreen().is_none() {
            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        self.keyboard = if focused && self.interactive {
            #[cfg(windows)]
            match Grab::new(window, self.proxy.clone()) {
                Ok(grab) => {
                    if self.stats.is_some() {
                        eprintln!(
                            "keyboard: foreground grab active (DirectInput buffered) kanji={}",
                            grab.kanji_mode()
                        );
                    }
                    Some(grab)
                }
                Err(e) => return self.fail(events, e.context("Cannot grab keyboard")),
            }
            #[cfg(not(windows))]
            Grab::new(window)
                .inspect_err(|e| eprintln!("Cannot inhibit local keyboard shortcuts: {e}"))
                .ok()
        } else {
            None
        };
        if !self.interactive {
            return;
        }
        let mode = if focused {
            // A hidden Win32 cursor is pinned to the center. Movement comes
            // from DeviceEvent::MouseMotion, independent of cursor position.
            CursorGrabMode::Confined
        } else {
            CursorGrabMode::None
        };
        if let Err(e) = window.set_cursor_grab(mode) {
            eprintln!("Cannot set pointer confinement: {e}");
        }
        window.set_cursor_visible(!focused);
        if !focused {
            for msg in self.input.release() {
                self.send_input(events, msg);
            }
        }
    }
}

impl ApplicationHandler<ViewerEvent> for Viewer {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let [w, h] = self.source;
        let attrs = Window::default_attributes()
            .with_fullscreen(Some(Fullscreen::Borderless(self.monitor.take())))
            .with_title(format!("Axial · {w}×{h}"))
            .with_inner_size(PhysicalSize::new(w, h));
        let window = match events.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => return self.fail(events, e.into()),
        };
        // Win32 only exposes the HWND on the event loop thread.
        let mut player = match Presenter::new(window.clone(), self.source, self.stats.is_some()) {
            Ok(player) => player,
            Err(e) => return self.fail(events, e),
        };
        let mut frames = self.video.subscribe();
        self.video
            .send_modify(|f| f.size = window.inner_size().into());
        let focused = window.has_focus();
        self.window = Some(window);
        self.focus(events, focused);
        let proxy = self.proxy.clone();
        let control = self.tx.clone();
        tokio::task::spawn_blocking(move || {
            let rt = tokio::runtime::Handle::current();
            let mut acknowledged = 0;
            while rt.block_on(frames.changed()).is_ok() {
                let f = frames.borrow_and_update().clone();
                if f.frame.is_empty() {
                    continue;
                }
                match player.present(&f.frame, f.size) {
                    Ok(true) if f.id != acknowledged => {
                        if control.blocking_send(Control::KeyReady(f.id)).is_err() {
                            break;
                        }
                        acknowledged = f.id;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = proxy.send_event(ViewerEvent::Error(e));
                        break;
                    }
                }
            }
        });
    }
    fn user_event(&mut self, events: &ActiveEventLoop, event: ViewerEvent) {
        match event {
            ViewerEvent::Error(e) => self.fail(events, e),
            #[cfg(windows)]
            ViewerEvent::KeyboardReady => {
                let Some(grab) = &self.keyboard else { return };
                let keys = match grab.read() {
                    Ok(keys) => keys,
                    Err(e) => {
                        return self.fail(events, e.context("Cannot read DirectInput keyboard"));
                    }
                };
                for (code, transitions) in keys {
                    self.key(events, code, transitions);
                    if !self.focused {
                        break;
                    }
                }
            }
        }
    }
    fn exiting(&mut self, events: &ActiveEventLoop) {
        self.focus(events, false);
    }
    fn device_event(&mut self, events: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if self.focused
            && let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
        {
            self.send_input(events, Control::Motion { dx, dy });
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(size) => self.video.send_modify(|f| f.size = size.into()),
            WindowEvent::Focused(focused) => self.focus(events, focused),
            #[cfg(not(windows))]
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if self.focused && self.interactive && !event.repeat => {
                use winit::platform::scancode::PhysicalKeyExtScancode;
                let code = event
                    .physical_key
                    .to_scancode()
                    .filter(|c| (1..=767).contains(c));
                self.key(events, code.map(|c| c as u16), &[event.state.is_pressed()]);
            }
            event if self.focused && self.interactive => {
                if let Some(msg) = self.input.handle(event) {
                    self.send_input(events, msg);
                }
            }
            _ => {}
        }
    }
}

async fn frames(
    conn: quinn::Connection,
    output: watch::Sender<Latest>,
    control: mpsc::Sender<Control>,
    stats: bool,
) -> Result<()> {
    let period = Duration::from_secs(1);
    let first = tokio::time::Instant::now() + period;
    let mut report = tokio::time::interval_at(first, period);
    report.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = Instant::now();
    let mut udp = conn.stats().udp_rx.bytes;
    let mut received = 0u64;
    let mut count = 0u64;
    let mut q_sum = 0u64;
    let mut screen = 0u64;
    let mut intrabc = 0u64;
    let mut decoder = video::Receiver::default();
    let mut latest = 0;
    let mut check = tokio::time::interval_at(first, period);
    loop {
        tokio::select! {
            data=conn.read_datagram()=>{
                check.reset();
                if let Some((id,bytes))=decoder.push(&data?)?{
                    if stats {
                        let (q, sct, ibc) = axial_rd_video::frame_stats(&bytes)?;
                        q_sum += u64::from(q);
                        screen += u64::from(sct);
                        intrabc += u64::from(ibc);
                        received += bytes.len() as u64;
                        count += 1;
                    }
                    latest=id;
                    output.send_modify(|f| { f.id=id; f.frame=bytes.into(); });
                }
            }
            // Keep measuring during idle periods and incomplete frames. The
            // refresh timer, unlike the reporting interval, resets on traffic.
            _ = report.tick(), if stats => {
                let snapshot = conn.stats();
                let now = Instant::now();
                let elapsed = now.duration_since(last).as_secs_f64();
                let mbps = 8e-6 / elapsed;
                let q = if count == 0 { "-".into() } else { format!("{:.1}", q_sum as f64 / count as f64) };
                eprintln!(
                    "video received {:.1} fps  AV1={:.2} Mbps  UDP={:.2} Mbps  incomplete={}  Qavg={q}  SCT={screen}/{count}  IntraBC={intrabc}  RTT={:.1} ms",
                    count as f64 / elapsed,
                    received as f64 * mbps,
                    (snapshot.udp_rx.bytes - udp) as f64 * mbps,
                    decoder.take_incomplete(),
                    snapshot.path.rtt.as_secs_f64() * 1000.,
                );
                last = now;
                udp = snapshot.udp_rx.bytes;
                received = 0;
                count = 0;
                q_sum = 0;
                screen = 0;
                intrabc = 0;
            }
            // The final update may have been lost in its entirety.
            _=check.tick()=>control.send(Control::Refresh(latest)).await?,
        }
    }
}

pub async fn run(
    display: Option<Display>,
    conn: quinn::Connection,
    mut tx: quinn::SendStream,
    mut rx: quinn::RecvStream,
    source: [u32; 2],
    interactive: bool,
    stats: bool,
) -> Result<quinn::SendStream> {
    let (mut events, monitor) = match display {
        Some(display) => (display.events, Some(display.monitor)),
        None => (EventLoop::with_user_event().build()?, None),
    };
    let proxy = events.create_proxy();
    let (sender, mut controls) = mpsc::channel(4096);
    let (video, _) = watch::channel(Latest::default());
    let start = Instant::now();
    let reader = tokio::spawn({
        let proxy = proxy.clone();
        let frames = frames(conn, video.clone(), sender.clone(), stats);
        async move {
            let responses = async {
                loop {
                    match receive::<Reply>(&mut rx).await? {
                        Reply::Pong(token) if stats => {
                            let elapsed = start
                                .elapsed()
                                .checked_sub(Duration::from_micros(token))
                                .context("invalid input acknowledgement")?;
                            eprintln!(
                                "input {token} acknowledged {:.2} ms",
                                elapsed.as_secs_f64() * 1000.
                            );
                        }
                        Reply::Error(e) => break Err::<(), _>(anyhow::anyhow!("server: {e}")),
                        other => bail!("unexpected message: {other:?}"),
                    }
                }
            };
            let error = tokio::select! {
                result=frames=>result.expect_err("video loop runs until an error"),
                result=responses=>result.expect_err("reply loop runs until an error"),
            };
            let _ = proxy.send_event(ViewerEvent::Error(error));
        }
    });
    let writer = tokio::spawn({
        let proxy = proxy.clone();
        async move {
            while let Some(msg) = controls.recv().await {
                if let Err(e) = send(&mut tx, &msg).await {
                    let _ = proxy.send_event(ViewerEvent::Error(e));
                    bail!("input stream closed")
                }
            }
            Ok::<_, anyhow::Error>(tx)
        }
    });
    let mut viewer = Viewer {
        monitor,
        window: None,
        source,
        keyboard: None,
        focused: false,
        interactive,
        input: Input::default(),
        tx: sender,
        video,
        proxy,
        error: None,
        stats: stats.then_some(InputStats {
            start,
            next: start,
            count: 0,
            keyboard: 0,
            keyboard_received: 0,
            keyboard_down: 0,
        }),
    };
    let result = events.run_app_on_demand(&mut viewer);
    reader.abort();
    let err = viewer.error.take();
    drop(viewer);
    result?;
    if let Some(e) = err {
        return Err(e);
    }
    tokio::time::timeout(Duration::from_secs(2), writer)
        .await
        .context("input shutdown timeout")??
}
