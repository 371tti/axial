use crate::input::Input;
use anyhow::{Context, Result, bail};
use axial_rd_protocol::{Control, Reply, receive, send, video};
use axial_rd_video::Presenter;
use std::{sync::Arc, time::Duration};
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
        self.window = Some(window.clone());
        let mut frames = self.video.subscribe();
        self.video
            .send_modify(|f| f.size = window.inner_size().into());
        let errors = self.errors.clone();
        let source = self.source;
        tokio::task::spawn_blocking(move || {
            let result = (|| -> Result<()> {
                let mut player = Presenter::new(&*window, source)?;
                let rt = tokio::runtime::Handle::current();
                while rt.block_on(frames.changed()).is_ok() {
                    let f = frames.borrow_and_update().clone();
                    if !f.frame.is_empty() {
                        player.present(&f.frame, f.size)?;
                    }
                }
                Ok(())
            })();
            if let Err(e) = result {
                let _ = errors.send_event(e);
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
) -> Result<()> {
    let mut decoder = video::Receiver::default();
    let mut latest = 0;
    let mut check = tokio::time::interval(Duration::from_secs(1));
    check.tick().await;
    loop {
        tokio::select! {
            data=conn.read_datagram()=>{
                if let Some((id,bytes))=decoder.push(&data?)?{
                    latest=id;
                    check.reset();
                    output.send_modify(|f|f.frame=bytes.into());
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
) -> Result<quinn::SendStream> {
    let events = EventLoop::<anyhow::Error>::with_user_event().build()?;
    let errors = events.create_proxy();
    let (sender, mut controls) = mpsc::channel(4096);
    let (video, _) = watch::channel(Latest::default());
    let reader = tokio::spawn({
        let errors = errors.clone();
        let frames = frames(conn, video.clone(), sender.clone());
        async move {
            let error = tokio::select! {
                result=frames=>result.unwrap_err(),
                result=receive::<Reply>(&mut rx)=>match result{
                    Ok(Reply::Error(e))=>anyhow::anyhow!("server: {e}"),
                    Ok(other)=>anyhow::anyhow!("unexpected message: {other:?}"),
                    Err(e)=>e,
                }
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
