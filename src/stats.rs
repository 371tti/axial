use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    time::{Duration, Instant},
};

use axial_renderer::{Content, DrawItem, Renderer, SubmissionTime};

use crate::{
    Result,
    desktop::{Damage, label},
};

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
            "event,at_ns,viewport,frame,layout_ns,list_ns,record_ns,gpu_ns,reasons,redraw_pixels,full_redraw,upload_bytes,copy_bytes,wake,damage_rects,redraw_rects,draw_calls,shm_bytes,scanout_copy_bytes,refresh_millihz,missing_pixels,buffer_damage_pixels,replayed"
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
            "{event},{},,,,,,,,,,,,{},,,,,,,,,",
            Self::now(),
            wake.bits()
        )?;
        Ok(())
    }

    // A commit can be replaced before upload or sampled by several views.
    pub fn attachment(&mut self, shm_bytes: Option<u64>, pixels: u64) -> Result<()> {
        let kind = if shm_bytes.is_some() { "shm" } else { "dmabuf" };
        write!(self.0, "{kind},{},,,,,,,,,,,,,,,,", Self::now())?;
        if let Some(bytes) = shm_bytes {
            write!(self.0, "{bytes}")?;
        }
        writeln!(self.0, ",,,,{pixels},")?;
        Ok(())
    }

    pub fn inspect(
        &mut self,
        id: usize,
        layout: Option<Duration>,
        list: Option<Duration>,
    ) -> Result<()> {
        write!(self.0, "inspect,{},{id},", Self::now())?;
        for time in [layout, list] {
            write!(self.0, ",")?;
            if let Some(time) = time {
                write!(self.0, "{}", time.as_nanos())?;
            }
        }
        writeln!(self.0, ",,,,,,,,,,,,,,,,,")?;
        Ok(())
    }

    pub fn submit(
        &mut self,
        view: impl std::fmt::Display,
        time: SubmissionTime,
        cpu: Option<(Duration, Duration)>,
        reasons: Damage,
    ) -> Result<()> {
        write!(
            self.0,
            "submit,{},{view},{},",
            time.submitted.as_nanos(),
            time.frame_id
        )?;
        if let Some((layout, list)) = cpu {
            write!(self.0, "{},{}", layout.as_nanos(), list.as_nanos())?;
        } else {
            write!(self.0, ",")?;
        }
        write!(
            self.0,
            ",{},,{},{},{},{},{},,{},{},{},,{},",
            time.recording.as_nanos(),
            reasons.bits(),
            time.redraw_pixels,
            time.full_redraw.unwrap_or_default(),
            time.upload_bytes,
            time.copy_bytes,
            time.damage_rects,
            time.redraw_rects,
            time.draw_calls,
            time.scanout_copy_bytes
        )?;
        write!(self.0, ",")?;
        if let Some(pixels) = time.missing_pixels {
            write!(self.0, "{pixels}")?;
        }
        writeln!(self.0, ",,{}", u8::from(time.replayed))?;
        Ok(())
    }

    pub fn complete(&mut self, frame: u64, gpu: Option<Duration>) -> Result<()> {
        write!(self.0, "gpu,{},,{frame},,,,", Self::now())?;
        if let Some(time) = gpu {
            write!(self.0, "{}", time.as_nanos())?;
        }
        writeln!(self.0, ",,,,,,,,,,,,,,,")?;
        Ok(())
    }

    pub fn flip(
        &mut self,
        view: usize,
        frame: u64,
        time: Duration,
        refresh_millihz: u32,
    ) -> Result<()> {
        writeln!(
            self.0,
            "flip,{},{view},{frame},,,,,,,,,,,,,,,,{refresh_millihz},,,",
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
