use crate::input::Input;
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
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

#[derive(Clone, Default)]
struct Latest {
    id: u64,
    frame: Arc<[u8]>,
    size: [u32; 2],
}

struct Viewer {
    window: Option<Arc<Window>>,
    source: [u32; 2],
    input: Option<Input>,
    tx: mpsc::Sender<Control>,
    video: watch::Sender<Latest>,
    errors: winit::event_loop::EventLoopProxy<anyhow::Error>,
    error: Option<anyhow::Error>,
    stats: Option<InputStats>,
}

struct InputStats {
    start: Instant,
    next: Instant,
    count: u64,
}

impl InputStats {
    fn sample(&mut self, tx: &mpsc::Sender<Control>) {
        self.count += 1;
        let now = Instant::now();
        if now >= self.next {
            // The server processes each preceding input through the Seat before replying.
            let token = now.duration_since(self.start).as_micros() as u64;
            let queued = tx.max_capacity() - tx.capacity();
            if tx.try_send(Control::Ping(token)).is_ok() {
                eprintln!("input {token} queued={queued} total={}", self.count);
                self.next = now + Duration::from_secs(1);
            }
        }
    }
}

impl ApplicationHandler<anyhow::Error> for Viewer {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let [w, h] = self.source;
        let attrs = Window::default_attributes()
            .with_title(format!("Axial · {w}×{h}"))
            .with_inner_size(PhysicalSize::new(w, h));
        let window = match events.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => return self.user_event(events, e.into()),
        };
        window.set_cursor_visible(self.input.is_none());
        // Win32 only exposes the HWND on the event loop thread.
        let mut player = match Presenter::new(window.clone(), self.source, self.stats.is_some()) {
            Ok(player) => player,
            Err(e) => return self.user_event(events, e),
        };
        let mut frames = self.video.subscribe();
        self.video
            .send_modify(|f| f.size = window.inner_size().into());
        self.window = Some(window);
        let errors = self.errors.clone();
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
                        let _ = errors.send_event(e);
                        break;
                    }
                }
            }
        });
    }
    fn user_event(&mut self, events: &ActiveEventLoop, error: anyhow::Error) {
        self.error = Some(error);
        events.exit();
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(size) => self.video.send_modify(|f| f.size = size.into()),
            other => {
                if let Some(input) = &mut self.input {
                    let mut failed = false;
                    input.handle(other, self.source, self.video.borrow().size, |msg| {
                        if self.tx.try_send(msg).is_err() {
                            failed = true;
                        } else if let Some(stats) = &mut self.stats {
                            stats.sample(&self.tx);
                        }
                    });
                    if failed {
                        self.user_event(events, anyhow::anyhow!("input connection stalled"));
                    }
                }
            }
        }
    }
}

async fn frames(
    conn: quinn::Connection,
    output: watch::Sender<Latest>,
    control: mpsc::Sender<Control>,
    stats: bool,
) -> Result<()> {
    let mut report = Instant::now();
    let mut received = 0u64;
    let mut count = 0u64;
    let mut decoder = video::Receiver::default();
    let mut latest = 0;
    let mut check = tokio::time::interval(Duration::from_secs(1));
    check.tick().await;
    loop {
        tokio::select! {
            data=conn.read_datagram()=>{
                if let Some((id,bytes))=decoder.push(&data?)?{
                    if stats {
                        received += bytes.len() as u64;
                        count += 1;
                        let elapsed = report.elapsed().as_secs_f64();
                        if elapsed >= 1. {
                            eprintln!("video received {:.1} fps  {:.2} Mbps", count as f64 / elapsed, received as f64 * 8e-6 / elapsed);
                            report = Instant::now();
                            received = 0;
                            count = 0;
                        }
                    }
                    latest=id;
                    check.reset();
                    output.send_modify(|f| { f.id=id; f.frame=bytes.into(); });
                }
            }
            // The final update may have been lost in its entirety.
            _=check.tick()=>control.send(Control::Refresh(latest)).await?,
        }
    }
}

pub async fn run(
    conn: quinn::Connection,
    mut tx: quinn::SendStream,
    mut rx: quinn::RecvStream,
    source: [u32; 2],
    interactive: bool,
    stats: bool,
) -> Result<quinn::SendStream> {
    let events = EventLoop::<anyhow::Error>::with_user_event().build()?;
    let errors = events.create_proxy();
    let (sender, mut controls) = mpsc::channel(4096);
    let (video, _) = watch::channel(Latest::default());
    let start = Instant::now();
    let reader = tokio::spawn({
        let errors = errors.clone();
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
                result=frames=>result.unwrap_err(),
                result=responses=>result.unwrap_err(),
            };
            let _ = errors.send_event(error);
        }
    });
    let writer = tokio::spawn({
        let errors = errors.clone();
        async move {
            while let Some(msg) = controls.recv().await {
                if let Err(e) = send(&mut tx, &msg).await {
                    let _ = errors.send_event(e);
                    bail!("input stream closed")
                }
            }
            Ok::<_, anyhow::Error>(tx)
        }
    });
    let mut viewer = Viewer {
        window: None,
        source,
        input: interactive.then(Input::default),
        tx: sender,
        video,
        errors,
        error: None,
        stats: stats.then_some(InputStats {
            start,
            next: start,
            count: 0,
        }),
    };
    let result = events.run_app(&mut viewer);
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
