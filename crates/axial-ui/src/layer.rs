//! The compositor hands us one already connected WAYLAND_SOCKET for the owning Seat.
//! Open the layer directly. App::run_shell probes the GPU on a separate connection first.
use anti_webui::{
    core::{
        Ui, channel, event::WindowEvent, geometry::SizeI, layer::*, platform::PlatformRequest,
        window,
    },
    prelude::Div,
    wgpu::{FrameResult, Gpu, WindowRenderer},
};
use anti_webui_wayland::{Ctx, SurfaceId, WaylandHandler, WindowOptions};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

type Error = Box<dyn std::error::Error>;

pub fn run(output: String, width: i32, top: i32, root: impl FnOnce() -> Div) -> Result<(), Error> {
    let mut ui = Ui::new(root);
    let height = ui.measure_content().height;
    ui.set_fit_content(false, true);
    let options = WindowOptions {
        width,
        height,
        layer: Some(LayerSpec {
            namespace: "axial-wmc".into(),
            output: Some(output),
            layer: Layer::Overlay,
            keyboard: Keyboard::Exclusive,
            anchor: Anchor::TOP,
            exclusive: Exclusive::Ignore,
            margin: Margin {
                top,
                ..Default::default()
            },
            width: LayerSize::Fixed(width),
            height: LayerSize::Content,
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut panel = Panel {
        ui,
        renderer: None,
        asked: None,
        listening: false,
        error: None,
    };
    anti_webui_wayland::run(options, &mut panel)?;
    panel.error.map_or(Ok(()), Err)
}

struct Panel {
    ui: Ui,
    renderer: Option<(WindowRenderer, Gpu)>,
    asked: Option<SizeI>,
    listening: bool,
    error: Option<Error>,
}

impl Panel {
    fn process(&mut self, ctx: &mut Ctx<'_>) {
        if !self.listening {
            let Some(wake) = ctx.waker() else {
                self.error = Some("cannot wake the command panel".into());
                return ctx.exit();
            };
            self.ui.set_image_waker(Arc::new(wake));
            self.listening = true;
            channel::pump();
        }
        self.ui.update();
        for request in self.ui.take_requests() {
            match request {
                PlatformRequest::SetCursor(cursor) => ctx.set_cursor(cursor),
                PlatformRequest::SetIme(ime) => ctx.set_ime(ime),
                PlatformRequest::SetClipboard { kind, text } => ctx.set_clipboard(kind, text),
                PlatformRequest::Paste(kind) => ctx.request_paste(kind),
                PlatformRequest::Close => ctx.exit(),
                _ => {}
            }
        }
        if window::quitting() {
            ctx.exit()
        } else if self.ui.needs_redraw() {
            ctx.request_redraw()
        }
    }
}

impl WaylandHandler for Panel {
    fn event(&mut self, ctx: &mut Ctx<'_>, event: WindowEvent) {
        self.ui.handle_event(event);
        self.process(ctx);
    }
    fn deadline(&mut self, now: Instant) -> Option<Instant> {
        self.ui.next_deadline(now)
    }
    fn timer(&mut self, ctx: &mut Ctx<'_>, now: Instant) {
        self.ui.tick(now);
        self.process(ctx)
    }
    fn woken(&mut self, ctx: &mut Ctx<'_>) {
        channel::pump();
        self.process(ctx)
    }
    fn frame(&mut self, ctx: &mut Ctx<'_>) {
        let now = Instant::now();
        self.ui.animate(now);
        self.ui.update();
        if let Some(mut size) = self.ui.content_size() {
            size.width = ctx.logical_size().width;
            if self.asked != Some(size) {
                self.asked = Some(size);
                ctx.set_layer_content_size(size);
                if size != ctx.logical_size() {
                    ctx.request_redraw_after(Duration::from_millis(100));
                    return;
                }
            }
        }
        let mut scene = self.ui.paint(now);
        scene.clear = anti_webui::prelude::Color::TRANSPARENT;
        let surface = SurfaceId::Window;
        if self.renderer.is_none() {
            let Some((display, window)) = ctx.raw_handles(surface) else {
                self.error = Some("command panel closed before GPU initialization".into());
                return ctx.exit();
            };
            let Some(feedback) = ctx.dmabuf_feedback() else {
                self.error = Some("missing compositor DMA-BUF feedback".into());
                return ctx.exit();
            };
            let device = feedback.main_device;
            // Vulkan WSI owns presentation fences. Select the compositor GPU even on hybrid systems.
            ctx.disable_explicit_sync();
            match Gpu::for_dmabuf(device).and_then(|(gpu, _)| {
                // SAFETY: run keeps both handles alive through exit, where we drop the renderer.
                let renderer =
                    unsafe { gpu.add_window(display, window, scene.width, scene.height) }?;
                Ok((gpu, renderer))
            }) {
                Ok((gpu, renderer)) => self.renderer = Some((renderer, gpu)),
                Err(e) => {
                    self.error = Some(e.into());
                    return ctx.exit();
                }
            }
        }
        let (renderer, gpu) = self
            .renderer
            .as_mut()
            .expect("successful panel initialization stores both the renderer and GPU");
        ctx.prepare_commit(surface);
        match renderer.present(gpu, &scene) {
            FrameResult::Presented => ctx.committed(surface),
            FrameResult::Skipped => ctx.request_redraw(),
        }
        self.process(ctx);
    }
    fn exit(&mut self) {
        self.renderer.take();
    }
}
