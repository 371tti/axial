use crate::{
    Args, Call,
    actions::{self, Act},
};
use anyhow::{Context, Result, ensure};
use axial_desktop::{CameraCommand, Seat, SeatInfo, View, capture::Capture};
use base64::{Engine, engine::general_purpose::STANDARD};
use rmcp::model::{CallToolResult as Reply, ContentBlock};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, from_value, json};
use std::{fs::File, os::unix::fs::FileExt, time::Duration};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, sleep_until, timeout},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// Name for a newly created camera only.
    viewport: Option<String>,
    /// Name shown beside the AI cursor. Required with input.
    seat: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Windows {}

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
    origin: Option<[i64; 2]>,
    delta: Option<[i64; 2]>,
    #[schemars(range(min = 0.05, max = 20.0))]
    zoom: Option<f64>,
}

fn camera_info(info: SeatInfo) -> Value {
    json!({"origin":info.origin,"zoom":info.scale,"pointer":info.pointer,"focused_window":info.focus})
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Observe {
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

struct Observation {
    id: String,
    region: [u32; 4],
    pixels: Vec<u8>,
    used: bool,
}

pub struct Desktop {
    name: String,
    size: [u32; 2],
    capture: Capture,
    file: File,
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
    pub async fn serve(args: Args, mut calls: mpsc::Receiver<Call>) -> Result<()> {
        while let Some((request, mut reply)) = calls.recv().await {
            if request.name != "start" {
                let _ = reply.send(error("call start first to name your session"));
                continue;
            }
            let params = Value::Object(request.arguments.unwrap_or_default());
            let result = tokio::select! {
                _ = reply.closed() => continue,
                result = Self::open(&args, params) => result,
            };
            match result {
                Ok(desktop) => {
                    if reply.send(Reply::structured(desktop.identity())).is_ok() {
                        return desktop.run(calls).await;
                    }
                }
                Err(e) => {
                    let _ = reply.send(error(format!("{e:#}")));
                }
            }
        }
        Ok(())
    }

    async fn open(args: &Args, params: Value) -> Result<Self> {
        let Start {
            viewport,
            seat: owner,
        } = from_value(params)?;
        match (args.input, &owner) {
            (true, Some(name)) => axial_desktop::check_name(name)?,
            (true, None) => anyhow::bail!("name your input seat"),
            (false, Some(_)) => anyhow::bail!("omit seat in read-only mode"),
            (false, None) => {}
        }
        let name = match (&args.viewport, viewport) {
            (Some(fixed), None) => fixed.clone(),
            (None, Some(name)) => name,
            (Some(_), Some(_)) => anyhow::bail!("omit viewport for a host-selected camera"),
            (None, None) => anyhow::bail!("name the new viewport"),
        };
        let view = View::open(name.clone(), args.create)?;
        let size = view.extent;
        let seat = match &owner {
            Some(name) => Some(timeout(Duration::from_secs(3), Seat::claim(name, &view)).await??),
            None => None,
        };
        let (capture, file) = Capture::shm(view)?;
        Ok(Self {
            name,
            size,
            capture,
            file,
            seat,
            serial: 0,
            last: None,
        })
    }

    fn identity(&self) -> Value {
        let seat = self.seat.as_ref().map(|s| &s.name);
        json!({"viewport":self.name, "seat":seat, "size":self.size})
    }

    fn take_input(&mut self, id: &str) -> Result<&mut Seat> {
        let seat = self.seat.as_mut().context("input disabled")?;
        let last = self
            .last
            .as_mut()
            .filter(|o| o.id == id)
            .context("stale observation_id; observe again")?;
        ensure!(!last.used, "observation already used; observe again");
        last.used = true;
        Ok(seat)
    }

    async fn manage(&mut self, tool: &str, args: Value) -> Result<Value> {
        if tool == "windows" {
            let _: Windows = from_value(args)?;
            let state = self
                .seat
                .as_mut()
                .context("input disabled")?
                .windows()
                .await?;
            let windows: Vec<_> = state
                .windows
                .iter()
                .map(|w| {
                    json!({
                        "id":w.id,"app":w.app,"title":w.title,"rect":w.rect,
                        "minimized":w.minimized,"min":w.limits.min,"max":w.limits.max
                    })
                })
                .collect();
            return Ok(json!({"view":state.view,"grid":state.grid,"windows":windows}));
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
        let plan = self.take_input(&w.observation_id)?.wmc(&w.command).await?;
        Ok(json!({"destination":plan.destination(),"tiles":plan.tiles}))
    }

    // Only this loop owns the Wayland queue, the Seat and the latest pixels.
    async fn run(mut self, mut calls: mpsc::Receiver<Call>) -> Result<()> {
        'calls: loop {
            let (request, mut reply) = tokio::select! {
                result = self.capture.dispatch() => { result?; continue; },
                call = calls.recv() => match call { Some(call) => call, None => return Ok(()) },
            };
            if reply.is_closed() {
                continue;
            }
            let args = Value::Object(request.arguments.unwrap_or_default());
            if request.name == "start" {
                let _ = reply.send(error(
                    "session already started; observe to see the current target",
                ));
                continue;
            }
            if matches!(request.name.as_ref(), "windows" | "viewport" | "wmc") {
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
                        let _ = reply.send(error("control timed out; restart axial-mcp"));
                        return Ok(());
                    }
                }
                continue;
            }
            if request.name == "act" {
                let mut failed_index = 0;
                let plan = (|| {
                    let act: Act = from_value(args)?;
                    let (id, plan) = act.plan(self.size, &mut failed_index)?;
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
                    let outcome =
                        timeout(Duration::from_secs(3), actions::send(seat, events, &reply)).await;
                    match outcome {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => {
                            let rejected = text && !e.is::<std::io::Error>();
                            let _ = reply.send(action_error(i, i, e));
                            if rejected {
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
                let _ = reply.send(Reply::structured(json!({"completed":count})));
                continue;
            }
            let (region, deadline) = match self.region(&request.name, args) {
                Ok(params) => params,
                Err(e) => {
                    let _ = reply.send(error(e));
                    continue;
                }
            };
            match self.observe(region, deadline, &mut reply).await {
                Ok(Some(image)) => {
                    let _ = reply.send(image);
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = reply.send(error(e));
                    return Ok(());
                }
            }
        }
    }

    fn region(&self, tool: &str, args: Value) -> Result<([u32; 4], Option<Instant>)> {
        ensure!(matches!(tool, "observe" | "wait"), "unknown tool");
        let [width, height] = self.size;
        let (region, deadline) = if tool == "wait" {
            let Wait {
                observation_id,
                timeout_ms,
            } = from_value(args)?;
            let ms = timeout_ms.unwrap_or(1000);
            ensure!((1..=5000).contains(&ms), "timeout_ms must be 1 to 5000");
            (
                self.last
                    .as_ref()
                    .filter(|o| o.id == observation_id)
                    .context("stale observation_id; observe again")?
                    .region,
                Some(Instant::now() + Duration::from_millis(ms)),
            )
        } else {
            let Observe { region } = from_value(args)?;
            let rect = region.unwrap_or([0, 0, width, height]);
            let [x, y, w, h] = rect;
            ensure!(
                w > 0 && h > 0 && x < width && y < height && w <= width - x && h <= height - y,
                "invalid region"
            );
            (rect, None)
        };
        Ok((region, deadline))
    }

    async fn observe(
        &mut self,
        region: [u32; 4],
        deadline: Option<Instant>,
        reply: &mut oneshot::Sender<Reply>,
    ) -> Result<Option<Reply>> {
        let width = self.size[0];
        let [_, _, w, h] = region;
        let mut pixels = vec![0; (w * h * 3) as usize];
        let mut changed = false;
        loop {
            timeout(Duration::from_secs(3), self.capture.next())
                .await
                .context("capture timed out")??;
            if reply.is_closed() {
                return Ok(None);
            }
            read_rgb(&self.file, width, region, &mut pixels)?;
            let Some(end) = deadline else { break };
            changed = self.last.as_ref().expect("validated observation").pixels != pixels;
            if changed || Instant::now() >= end {
                break;
            }
            let next = end.min(Instant::now() + Duration::from_millis(50));
            tokio::select! {
                _ = reply.closed() => return Ok(None),
                _ = sleep_until(next) => {}
            }
        }
        let mut encoding = tokio::task::spawn_blocking(move || encode(pixels, w, h));
        let (pixels, png) = loop {
            tokio::select! {
                biased;
                _ = reply.closed() => return Ok(None),
                status = self.capture.dispatch() => status?,
                result = &mut encoding => break result??,
            }
        };
        self.serial += 1;
        let id = self.serial.to_string();
        let mut metadata = self.identity();
        metadata["observation_id"] = json!(id);
        metadata["region"] = json!(region);
        if let Some(seat) = &mut self.seat {
            metadata["camera"] = camera_info(timeout(Duration::from_secs(3), seat.info()).await??);
        }
        if deadline.is_some() {
            metadata["changed"] = changed.into();
        }
        let mut result = Reply::structured(metadata);
        result.content.push(ContentBlock::image(png, "image/png"));
        self.last = Some(Observation {
            id,
            region,
            pixels,
            used: false,
        });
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
