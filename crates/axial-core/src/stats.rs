use std::{
    fmt::{self, Display},
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    time::{Duration, Instant},
};

use axial_renderer::{Content, DrawItem, Renderer, SubmissionTime};

use crate::{Result, desktop::label};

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

// Format directly into the label or CSV row, including the caller's precision.
fn metric(value: Option<impl Display>, missing: &'static str) -> impl Display {
    fmt::from_fn(move |f| match &value {
        Some(value) => value.fmt(f),
        None => f.write_str(missing),
    })
}

fn ns(time: Option<Duration>) -> impl Display {
    metric(time.map(|t| t.as_nanos()), "")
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
        let [w, h] = size;
        let ms = |time: Option<Duration>| metric(time.map(|t| t.as_secs_f64() * 1000.), "N/A");
        let hz = metric(refresh.map(|n| f64::from(n) / 1000.), "N/A");
        let fps = metric(self.fps, "N/A");
        let [layout, draw, record] = self.cpu.map(|t| ms(self.frame_id.map(|_| t)));
        let mut text = format!(
            "View {id}  {w}x{h}  {hz:.2} Hz  {fps:.1} FPS  Frame {}\n\
             Submit {}  GPU {}  Flip {}  Discard {}\n\
             CPU ms  Layout {layout:.2}  List {draw:.2}  Record {record:.2}  GPU {:.2}\n\
             Flip #{}  Interval {:.2} ms  Submit->Flip {:.2} ms\n",
            metric(self.frame_id, "N/A"),
            self.submitted,
            self.completed,
            self.presented,
            self.discarded,
            ms(self.gpu),
            metric(self.flip_id, "N/A"),
            ms(self.interval),
            ms(self.latency),
        );
        for (name, _) in self.reasons.iter_names() {
            if !text.ends_with('\n') {
                text.push(' ');
            }
            text.push_str(name);
        }
        let texture = label(renderer, &text, ("Monospace", Default::default()))?;
        let [width, height] = texture.size();
        let scale = (w as f32 / width as f32)
            .min(h as f32 / height as f32)
            .min(1.);
        Ok(DrawItem::new(
            [0., 0., width as f32 * scale, height as f32 * scale],
            Content::Texture(texture, 1.),
        ))
    }
}

bitflags::bitflags! {
    #[derive(Default, Clone, Copy)]
    pub(crate) struct Wake: u8 {
        const WAYLAND = 1;
        const INPUT = 2;
        const DRM = 4;
        const CONTROL = 8;
        const DEADLINE = 16;
        const GPU = 32;
        const SYSTEM = 64;
    }
}

// Event rows share CLOCK_MONOTONIC. No sampling timer, including while idle.
pub(crate) struct Trace(BufWriter<File>);

impl Trace {
    pub fn create(path: &Path) -> Result<Self> {
        let mut trace = Self(BufWriter::new(File::create_new(path)?));
        writeln!(
            trace.0,
            "event,at_ns,viewport,frame,layout_ns,list_ns,record_ns,gpu_ns,reasons,redraw_pixels,full_redraw,upload_bytes,copy_bytes,wake,damage_rects,redraw_rects,draw_calls,shm_bytes"
        )?;
        trace.event("start", Wake::empty())?;
        Ok(trace)
    }

    fn now() -> u128 {
        let time: Duration = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .into();
        time.as_nanos()
    }

    pub fn event(&mut self, event: &str, wake: Wake) -> Result<()> {
        writeln!(
            self.0,
            "{event},{},,,,,,,,,,,,{},,,,",
            Self::now(),
            wake.bits()
        )?;
        Ok(())
    }

    // A commit can be replaced before upload or sampled by several views.
    pub fn shm(&mut self, bytes: u64) -> Result<()> {
        writeln!(self.0, "shm,{},,,,,,,,,,,,,,,,{bytes}", Self::now())?;
        Ok(())
    }

    pub fn inspect(
        &mut self,
        id: usize,
        layout: Option<Duration>,
        list: Option<Duration>,
    ) -> Result<()> {
        writeln!(
            self.0,
            "inspect,{},{id},,{},{},,,,,,,,,,,,",
            Self::now(),
            ns(layout),
            ns(list)
        )?;
        Ok(())
    }

    pub fn submit(
        &mut self,
        view: impl Display,
        time: SubmissionTime,
        cpu: Option<(Duration, Duration)>,
        reasons: Damage,
    ) -> Result<()> {
        let (layout, list) = cpu.unzip();
        writeln!(
            self.0,
            "submit,{},{view},{},{},{},{},,{},{},{},{},{},,{},{},{},",
            time.submitted.as_nanos(),
            time.frame_id,
            ns(layout),
            ns(list),
            time.recording.as_nanos(),
            reasons.bits(),
            time.redraw_pixels,
            time.full_redraw.unwrap_or_default(),
            time.upload_bytes,
            time.copy_bytes,
            time.damage_rects,
            time.redraw_rects,
            time.draw_calls
        )?;
        Ok(())
    }

    pub fn complete(&mut self, frame: u64, gpu: Option<Duration>) -> Result<()> {
        writeln!(
            self.0,
            "gpu,{},,{frame},,,,{},,,,,,,,,,",
            Self::now(),
            ns(gpu)
        )?;
        Ok(())
    }

    pub fn flip(&mut self, view: usize, frame: u64, time: Duration) -> Result<()> {
        writeln!(
            self.0,
            "flip,{},{view},{frame},,,,,,,,,,,,,,",
            time.as_nanos()
        )?;
        Ok(())
    }

    pub fn finish(&mut self) -> Result<()> {
        self.event("end", Wake::empty())?;
        self.0.flush()?;
        Ok(())
    }
}
