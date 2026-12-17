use crate::{
    Call,
    actions::{self, Act},
};
use anyhow::{Context, Result, ensure};
use axial_desktop::{Seat, capture::Capture};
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
    pub fn new(
        name: String,
        size: [u32; 2],
        capture: Capture,
        file: File,
        seat: Option<Seat>,
    ) -> Self {
        Self {
            name,
            size,
            capture,
            file,
            seat,
            serial: 0,
            last: None,
        }
    }

    // Only this loop owns the Wayland queue, the Seat and the latest pixels.
    pub async fn run(mut self, mut calls: mpsc::Receiver<Call>) -> Result<()> {
        loop {
            let (request, mut reply) = tokio::select! {
                result = self.capture.dispatch() => { result?; continue; },
                call = calls.recv() => match call { Some(call) => call, None => return Ok(()) },
            };
            if reply.is_closed() {
                continue;
            }
            let args = Value::Object(request.arguments.unwrap_or_default());
            if request.name == "act" {
                let mut failed_index = 0;
                let plan = (|| {
                    let act: Act = from_value(args)?;
                    ensure!(self.seat.is_some(), "input disabled");
                    ensure!(
                        !self.latest(&act.observation_id)?.used,
                        "observation already used; observe again"
                    );
                    act.plan(self.size, &mut failed_index)
                })();
                let plan = match plan {
                    Ok(plan) => plan,
                    Err(e) => {
                        let _ = reply.send(action_error(0, failed_index, e));
                        continue;
                    }
                };
                let seat = self.seat.as_mut().expect("validated input access");
                self.last.as_mut().expect("validated observation").used = true;
                let count = plan.len();
                for (i, events) in plan.into_iter().enumerate() {
                    if reply.is_closed() {
                        break;
                    }
                    if let Err(e) =
                        timeout(Duration::from_secs(3), actions::send(seat, events, &reply))
                            .await
                            .context("input timed out")
                            .and_then(|r| r)
                    {
                        let _ = reply.send(action_error(i, i, e));
                        return Ok(());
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

    fn latest(&self, id: &str) -> Result<&Observation> {
        self.last
            .as_ref()
            .filter(|o| o.id == id)
            .context("stale observation_id; observe again")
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
                self.latest(&observation_id)?.region,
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
        let mut metadata =
            json!({"observation_id":id,"viewport":self.name,"size":self.size,"region":region});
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
