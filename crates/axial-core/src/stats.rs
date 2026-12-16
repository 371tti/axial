use std::time::{Duration, Instant};

use axial_renderer::{Content, DrawItem, Renderer, ShaderId, SubmissionTime};

use crate::{Result, desktop::label, draw::FULL_UV};

bitflags::bitflags! {
    #[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Damage: u8 {
        const SURFACE = 1;
        const WM = 2;
        const CURSOR = 4;
        const ANIMATION = 8;
        const CALLBACK = 16;
        const CAPTURE = 32;
        const OUTPUT = 64;
    }
}

#[derive(Default)]
pub(crate) struct Stats {
    pub submitted: u64,
    pub discarded: u64,
    completed: u64,
    presented: u64,
    last_flip: Option<Duration>,
    interval: Option<Duration>,
    latency: Option<Duration>,
    flip_id: Option<u64>,
    sample: Option<(Instant, u64)>,
    fps: Option<f64>,
    cpu: [Duration; 3],
    gpu: Option<Duration>,
    frame_id: Option<u64>,
    reasons: Damage,
}

impl Stats {
    pub fn complete(
        &mut self,
        time: SubmissionTime,
        gpu: Option<Duration>,
        layout: Duration,
        draw: Duration,
        reasons: Damage,
    ) {
        self.completed += 1;
        self.frame_id = Some(time.frame_id);
        self.cpu = [layout, draw, time.recording];
        self.gpu = gpu;
        self.reasons = reasons;
        let now = Instant::now();
        let (start, count) = self.sample.get_or_insert((now, self.completed));
        let elapsed = now.duration_since(*start);
        if elapsed >= Duration::from_secs(1) {
            self.fps = Some((self.completed - *count) as f64 / elapsed.as_secs_f64());
            self.sample = Some((now, self.completed));
        }
    }

    pub fn flip(&mut self, submission: SubmissionTime, at: Duration) {
        self.presented += 1;
        self.flip_id = Some(submission.frame_id);
        self.latency = at.checked_sub(submission.submitted);
        self.interval = self.last_flip.and_then(|last| at.checked_sub(last));
        self.last_flip = Some(at);
    }

    pub fn overlay(
        &self,
        renderer: &Renderer,
        id: usize,
        size: [u32; 2],
        refresh: Option<u32>,
    ) -> Result<DrawItem> {
        let ms = |time: Option<Duration>| {
            time.map(|t| format!("{:.2}", t.as_secs_f64() * 1000.))
                .unwrap_or("N/A".into())
        };
        let [w, h] = size;
        let hz = refresh
            .map(|n| format!("{:.2}", n as f64 / 1000.))
            .unwrap_or("N/A".into());
        let fps = self.fps.map(|n| format!("{n:.1}")).unwrap_or("N/A".into());
        let number = |n: Option<u64>| n.map(|v| v.to_string()).unwrap_or("N/A".into());
        let [layout, draw, record] = self.cpu.map(|t| ms(self.frame_id.map(|_| t)));
        let text = format!(
            "View {id}  {w}x{h}  {hz} Hz  {fps} FPS  Frame {}\nSubmit {}  GPU {}  Flip {}  Discard {}\nCPU ms  Layout {layout}  List {draw}  Record {record}  GPU {}\nFlip #{}  Interval {} ms  Submit->Flip {} ms\n{}",
            number(self.frame_id),
            self.submitted,
            self.completed,
            self.presented,
            self.discarded,
            ms(self.gpu),
            number(self.flip_id),
            ms(self.interval),
            ms(self.latency),
            self.reasons
                .iter_names()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
                .join(" ")
        );
        let (texture, width, height) = label(renderer, &text)?;
        let scale = (w as f32 / width as f32)
            .min(h as f32 / height as f32)
            .min(2.);
        Ok(DrawItem {
            rect: [0., 0., width as f32 * scale, height as f32 * scale],
            content: Content::Texture(texture, 1.),
            uv: FULL_UV,
            transition: None,
            shader: ShaderId::DEFAULT,
            parameters: [0.; 4],
        })
    }
}
