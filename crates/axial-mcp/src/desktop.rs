use crate::{
    Call, Host,
    actions::{self, Act},
};
use anyhow::{Context, Result, ensure};
use axial_desktop::{CameraCommand, Seat, SeatInfo, View, capture::Capture};
use base64::{Engine, engine::general_purpose::STANDARD};
use rmcp::model::{CallToolResult as Reply, ContentBlock};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, from_value, json};
use std::{fs::File, os::unix::fs::FileExt, time::Duration};
use tokio::{
    io::AsyncReadExt,
    sync::{mpsc, oneshot},
    time::{Instant, sleep_until, timeout},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// Name for a newly created camera only.
    viewport: String,
    size: Option<[u32; 2]>,
    /// Name shown on the cursor to other viewers. Required with input.
    seat: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wmc {
    observation_id: String,
    command: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    observation_id: String,
    /// Lower-left World position of the 1× view, even when zoomed.
    origin: Option<[i64; 2]>,
    /// World pixels to pan from the current origin. Right and up are positive.
    delta: Option<[i64; 2]>,
    /// Absolute centered scale. Lower it for more context or raise it for detail. 1 resets to native scale.
    #[schemars(range(min = 0.05, max = 20.0))]
    zoom: Option<f64>,
}

fn camera_info(info: SeatInfo) -> Value {
    json!({"origin":info.origin,"zoom":info.scale,"pointer":info.pointer,"focused_window":info.focus})
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Observe {
    source: Option<Source>,
    /// Crop [x, y, width, height] in full image pixels. Add [x,y] to crop-local coordinates for act.
    region: Option<[u32; 4]>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    observation_id: String,
    /// Defaults to 1000 milliseconds.
    #[schemars(range(min = 1, max = 5000))]
    timeout_ms: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Source {
    Work,
    Shared,
}

struct Observation {
    source: Source,
    id: String,
    region: [u32; 4],
    pixels: Vec<u8>,
    png: String,
    used: bool,
}

struct Screen {
    name: String,
    size: [u32; 2],
    capture: Capture,
    // A cancelled encoder may have consumed a change without publishing it.
    unread: bool,
    file: File,
}

impl Screen {
    fn new(view: View) -> Result<Self> {
        let name = view.name.clone();
        let size = view.extent;
        let (capture, file) = Capture::shm(view)?;
        Ok(Self {
            name,
            size,
            capture,
            unread: false,
            file,
        })
    }

    async fn dispatch(screen: &mut Option<Self>) -> Result<()> {
        match screen {
            Some(s) => s.capture.dispatch().await,
            None => std::future::pending().await,
        }
    }
}

#[derive(Default)]
pub struct Desktop {
    work: Option<Screen>,
    shared: Option<Screen>,
    seat: Option<Seat>,
    serial: u64,
    last: Option<Observation>,
}

pub fn error(reason: impl ToString) -> Reply {
    Reply::structured_error(json!({"reason":reason.to_string()}))
}

pub fn action_error(completed: usize, failed_index: usize, reason: impl ToString) -> Reply {
    Reply::structured_error(
        json!({"completed":completed,"failed_index":failed_index,"reason":reason.to_string()}),
    )
}

impl Desktop {
    // Tool discovery must not create outputs or reserve input devices.
    pub async fn serve(mut host: Host, mut calls: mpsc::Receiver<Call>) -> Result<()> {
        let mut serial = 0;
        while let Some((request, reply)) = calls.recv().await {
            let mut permit = match axial_desktop::mcp_session() {
                Ok(permit) => permit,
                Err(e) => {
                    let _ = reply.send(error(format!("{e:#}")));
                    continue;
                }
            };
            let mut session = Self {
                serial,
                ..Self::default()
            };
            // Drop all session resources together on finish, expiry or revocation.
            // Observation IDs must never repeat across sessions on this host.
            let mut signal = [0];
            tokio::select! {
                biased;
                revoked = permit.read(&mut signal) => { revoked?; },
                result = session.run(&mut host, &mut calls, (request,reply)) => {
                    if let Err(e) = result {
                        eprintln!("axial-mcp: session ended: {e:#}");
                    }
                },
            }
            serial = session.serial;
        }
        Ok(())
    }

    async fn open(&mut self, default_size: [u32; 2], input: bool, params: Value) -> Result<()> {
        let Start {
            viewport,
            size,
            seat: owner,
        } = from_value(params)?;
        match (input, &owner) {
            (true, Some(name)) => axial_desktop::check_name(name)?,
            (true, None) => anyhow::bail!("name your input seat"),
            (false, Some(_)) => anyhow::bail!("omit seat in read-only mode"),
            (false, None) => {}
        }
        let size = size
            .map(crate::valid_size)
            .transpose()
            .map_err(anyhow::Error::msg)?
            .unwrap_or(default_size);
        let view = View::create(&viewport, size, axial_desktop::Creator::Mcp)?;
        let seat = match &owner {
            Some(name) => Some(timeout(Duration::from_secs(3), Seat::claim(name, &view)).await??),
            None => None,
        };
        self.work = Some(Screen::new(view)?);
        self.seat = seat;
        Ok(())
    }

    fn screen(&mut self, source: Source) -> &mut Screen {
        match source {
            Source::Work => &mut self.work,
            Source::Shared => &mut self.shared,
        }
        .as_mut()
        .expect("validated capture source")
    }

    fn identity(&mut self, source: Source) -> Value {
        let seat = self
            .seat
            .as_ref()
            .filter(|_| source == Source::Work)
            .map(|s| s.name.clone());
        let screen = self.screen(source);
        json!({"viewport":screen.name,"seat":seat,"source":source,"size":screen.size})
    }

    fn stop_sharing(&mut self) {
        self.shared = None;
        if self
            .last
            .as_ref()
            .is_some_and(|o| o.source == Source::Shared)
        {
            self.last = None;
        }
    }

    fn take_input(&mut self, id: &str) -> Result<&mut Seat> {
        let seat = self.seat.as_mut().context("input disabled")?;
        let last = self
            .last
            .as_mut()
            .filter(|o| o.id == id)
            .context("stale observation_id; observe again")?;
        ensure!(
            last.source == Source::Work,
            "read-only observation; observe work again"
        );
        ensure!(!last.used, "observation already used; observe again");
        last.used = true;
        Ok(seat)
    }

    async fn manage(&mut self, tool: &str, args: Value) -> Result<Value> {
        if matches!(tool, "windows" | "viewports") {
            let _: NoArgs = from_value(args)?;
            let seat = self.seat.as_mut().context("input disabled")?;
            if tool == "viewports" {
                let work = &self
                    .work
                    .as_ref()
                    .expect("input requires a work viewport")
                    .name;
                return Ok(json!({"work":work, "viewports":seat.viewports().await?}));
            }
            return Ok(serde_json::to_value(seat.windows().await?)?);
        }
        if tool == "viewport" {
            let v: Viewport = from_value(args)?;
            let cmd = match (v.origin, v.delta, v.zoom) {
                (Some(xy), None, None) => CameraCommand::View(xy),
                (None, Some(xy), None) => CameraCommand::Pan(xy),
                (None, None, Some(scale)) if (0.05..=20.).contains(&scale) => {
                    CameraCommand::Zoom(scale)
                }
                _ => anyhow::bail!("provide exactly one of origin, delta or zoom (0.05 to 20)"),
            };
            return Ok(camera_info(
                self.take_input(&v.observation_id)?.camera(cmd).await?,
            ));
        }
        let w: Wmc = from_value(args)?;
        let result = self.take_input(&w.observation_id)?.wmc(&w.command).await?;
        Ok(serde_json::to_value(result)?)
    }

    // Only this loop owns the Wayland queue, the Seat and the latest pixels.
    async fn run(
        &mut self,
        host: &mut Host,
        calls: &mut mpsc::Receiver<Call>,
        first: Call,
    ) -> Result<()> {
        let mut first = Some(first);
        let mut held = Vec::new();
        'calls: loop {
            let (request, mut reply) = if let Some(call) = first.take() {
                call
            } else {
                // Only tool calls count as activity. Wayland events can arrive continuously.
                let idle =
                    tokio::time::sleep(Duration::from_secs(host.timing.idle_timeout_secs.into()));
                tokio::pin!(idle);
                loop {
                    tokio::select! {
                        biased;
                        _ = &mut idle => return Ok(()),
                        result = Screen::dispatch(&mut self.work) => result?,
                        result = Screen::dispatch(&mut self.shared) => {
                            if result.is_err() { self.stop_sharing(); }
                        },
                        call = calls.recv() => match call { Some(call) => break call, None => return Ok(()) },
                    }
                }
            };
            if reply.is_closed() {
                continue;
            }
            let args = Value::Object(request.arguments.unwrap_or_default());
            if request.name == "finish" {
                if let Err(e) = from_value::<NoArgs>(args) {
                    let _ = reply.send(error(e));
                    continue;
                }
                let _ = reply.send(Reply::structured(json!({"finished":true})));
                return Ok(());
            }
            if let Some(size) = host.create
                && self.work.is_none()
            {
                if request.name != "start" {
                    let _ = reply.send(error("call start first to name your session"));
                    continue;
                }
                let result = tokio::select! {
                    _ = reply.closed() => continue,
                    result = self.open(size,host.input,args) => result,
                };
                let response = match result {
                    Ok(()) => Reply::structured(self.identity(Source::Work)),
                    Err(e) => error(format!("{e:#}")),
                };
                if reply.send(response).is_err() {
                    return Ok(());
                }
                continue;
            }
            if request.name == "start" {
                let _ = reply.send(error(
                    "session already started; observe to see the current target",
                ));
                continue;
            }
            if matches!(
                request.name.as_ref(),
                "viewports" | "windows" | "viewport" | "wmc"
            ) {
                let operation = self.manage(&request.name, args);
                match timeout(Duration::from_secs(3), operation).await {
                    Ok(Ok(value)) => {
                        let _ = reply.send(Reply::structured(value));
                    }
                    Ok(Err(e)) => {
                        let _ = reply.send(error(&e));
                        if e.is::<std::io::Error>() {
                            return Ok(());
                        }
                    }
                    Err(_) => {
                        let _ = reply.send(error("control timed out; start a new session"));
                        return Ok(());
                    }
                }
                continue;
            }
            if request.name == "act" {
                let mut failed_index = 0;
                let plan = (|| {
                    let act: Act = from_value(args)?;
                    let (id, plan) = act.plan(
                        self.work.as_ref().context("no work viewport")?.size,
                        host.timing.cursor_duration_ms,
                        &held,
                        &mut failed_index,
                    )?;
                    failed_index = 0;
                    Ok::<_, anyhow::Error>((self.take_input(&id)?, plan))
                })();
                let (seat, plan) = match plan {
                    Ok(plan) => plan,
                    Err(e) => {
                        let _ = reply.send(action_error(0, failed_index, e));
                        continue;
                    }
                };
                let count = plan.len();
                for (i, events) in plan.into_iter().enumerate() {
                    if reply.is_closed() {
                        break;
                    }
                    let text = matches!(events, actions::Step::Text(_));
                    let hold = match &events {
                        actions::Step::Input(_, hold) => *hold,
                        _ => Duration::ZERO,
                    };
                    let outcome = timeout(
                        Duration::from_secs(3) + hold,
                        actions::send(seat, events, &mut held, &mut reply),
                    )
                    .await;
                    match outcome {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => {
                            let rejected = text && !e.is::<std::io::Error>();
                            let _ = reply.send(action_error(i, i, e));
                            if rejected && held.is_empty() {
                                continue 'calls;
                            }
                            return Ok(());
                        }
                        Err(_) => {
                            let _ = reply.send(action_error(i, i, "input timed out"));
                            return Ok(());
                        }
                    }
                }
                if reply
                    .send(Reply::structured(json!({"completed":count})))
                    .is_err()
                    && !held.is_empty()
                {
                    // A cancelled caller may never send the matching key-up.
                    return Ok(());
                }
                continue;
            }
            let (source, region, deadline) = match self.region(host, &request.name, args) {
                Ok(params) => params,
                Err(e) => {
                    let _ = reply.send(error(e));
                    continue;
                }
            };
            match self.observe(source, region, deadline, &mut reply).await {
                Ok(Some(image)) => {
                    let _ = reply.send(image);
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = reply.send(error(e));
                    if source == Source::Work {
                        return Ok(());
                    }
                    self.stop_sharing();
                }
            }
        }
    }

    fn region(
        &mut self,
        host: &mut Host,
        tool: &str,
        args: Value,
    ) -> Result<(Source, [u32; 4], Option<Instant>)> {
        if tool == "wait" {
            let Wait {
                observation_id,
                timeout_ms,
            } = from_value(args)?;
            let ms = timeout_ms.unwrap_or(1000);
            ensure!((1..=5000).contains(&ms), "timeout_ms must be 1 to 5000");
            let last = self
                .last
                .as_ref()
                .filter(|o| o.id == observation_id)
                .context("stale observation_id; observe again")?;
            return Ok((
                last.source,
                last.region,
                Some(Instant::now() + Duration::from_millis(ms)),
            ));
        }
        ensure!(tool == "observe", "unknown tool");
        let Observe { source, region } = from_value(args)?;
        let source = source.unwrap_or(if self.work.is_some() {
            Source::Work
        } else {
            Source::Shared
        });
        match source {
            Source::Work => ensure!(self.work.is_some(), "no work viewport"),
            Source::Shared if self.shared.is_none() => {
                // Consume the host authorization once. Never reopen a revoked
                // source by name or follow the pointer to a different display.
                let view = if std::mem::take(&mut host.share_current) {
                    View::current()?
                } else {
                    View::open(&host.viewport.take().context(
                        "sharing disabled or stopped; restart axial-mcp to share again",
                    )?)?
                };
                self.shared = Some(Screen::new(view)?);
            }
            _ => {}
        }
        let [width, height] = self.screen(source).size;
        let rect = region.unwrap_or([0, 0, width, height]);
        let [x, y, w, h] = rect;
        ensure!(
            w > 0 && h > 0 && x < width && y < height && w <= width - x && h <= height - y,
            "invalid region"
        );
        Ok((source, rect, None))
    }

    async fn observe(
        &mut self,
        source: Source,
        region: [u32; 4],
        deadline: Option<Instant>,
        reply: &mut oneshot::Sender<Reply>,
    ) -> Result<Option<Reply>> {
        let width = self.screen(source).size[0];
        let [_, _, w, h] = region;
        let mut pixels = Vec::new();
        let image = loop {
            let screen = self.screen(source);
            if let Some(end) = deadline {
                if !screen.unread {
                    tokio::select! {
                        biased;
                        _ = reply.closed() => return Ok(None),
                        _ = sleep_until(end) => break None,
                        result = screen.capture.next() => result?,
                    }
                    if !screen.capture.damaged(region) {
                        continue;
                    }
                }
            } else {
                timeout(Duration::from_secs(3), screen.capture.snapshot())
                    .await
                    .context("capture timed out")??;
            }
            screen.unread = true;
            if reply.is_closed() {
                return Ok(None);
            }
            pixels.resize((w * h * 3) as usize, 0);
            read_rgb(&screen.file, width, region, &mut pixels)?;
            if deadline.is_some()
                && self.last.as_ref().expect("validated observation").pixels == pixels
            {
                self.screen(source).unread = false;
                continue;
            }
            let mut encoding = tokio::task::spawn_blocking(move || encode(pixels, w, h));
            let image = loop {
                tokio::select! {
                    biased;
                    _ = reply.closed() => return Ok(None),
                    status = self.screen(source).capture.dispatch() => status?,
                    result = &mut encoding => break result??,
                }
            };
            break Some(image);
        };
        self.serial += 1;
        let id = self.serial.to_string();
        let mut metadata = self.identity(source);
        metadata["observation_id"] = json!(id);
        metadata["region"] = json!(region);
        if source == Source::Work
            && let Some(seat) = &mut self.seat
        {
            metadata["camera"] = camera_info(timeout(Duration::from_secs(3), seat.info()).await??);
        }
        if deadline.is_some() {
            metadata["changed"] = image.is_some().into();
        }
        let observation = if let Some((pixels, png)) = image {
            self.screen(source).unread = false;
            self.last.insert(Observation {
                source,
                id,
                region,
                pixels,
                png,
                used: false,
            })
        } else {
            let previous = self.last.as_mut().expect("wait requires an observation");
            previous.id = id;
            previous.used = false;
            previous
        };
        let mut result = Reply::structured(metadata);
        result
            .content
            .push(ContentBlock::image(&observation.png, "image/png"));
        Ok(Some(result))
    }
}

fn read_rgb(file: &File, width: u32, [x, y, w, h]: [u32; 4], pixels: &mut [u8]) -> Result<()> {
    let mut row = vec![0; (w * 4) as usize];
    for (line, out) in (y..y + h).zip(pixels.chunks_exact_mut((w * 3) as usize)) {
        file.read_exact_at(&mut row, u64::from((line * width + x) * 4))?;
        for (src, dst) in row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<3>().0)
        {
            *dst = [src[2], src[1], src[0]];
        }
    }
    Ok(())
}

fn encode(pixels: Vec<u8>, w: u32, h: u32) -> Result<(Vec<u8>, String)> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok((pixels, STANDARD.encode(data)))
}
