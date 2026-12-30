use std::{
    fs::File,
    io::{self, Write},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use axial_renderer::{Content, DrawItem, Renderer, SubmissionTime};
mod sample;
pub(crate) use sample::Sample;

use crate::{
    Result,
    desktop::{Damage, label},
};

// One completed viewport image. All consumers use the geometry and damage
// from submission, even if a resize arrived while the GPU was busy.
pub(crate) struct Frame {
    pub submission: SubmissionTime,
    pub gpu: Option<Duration>,
    pub layout: Duration,
    pub list: Duration,
    pub reasons: Damage,
    pub size: [u32; 2],
}

#[derive(Default)]
pub(crate) struct Stats {
    pub submitted: u64,
    pub discarded: u64,
    pub completed: u64,
    pub presented: u64,
    last_flip: Option<Duration>,
    pub interval: Option<Duration>,
    pub latency: Option<Duration>,
    flip_id: Option<u64>,
    sample: Option<(Instant, u64)>,
    fps: Option<f64>,
    cpu: [Duration; 3],
    gpu: Option<Duration>,
    frame_id: Option<u64>,
    reasons: Damage,
}

impl Stats {
    pub fn complete(&mut self, frame: &Frame) {
        self.frame_id = Some(frame.submission.frame_id);
        self.cpu = [frame.layout, frame.list, frame.submission.recording];
        self.gpu = frame.gpu;
        self.reasons = frame.reasons;
        let now = Instant::now();
        let (start, count) = self.sample.get_or_insert((now, self.completed));
        let elapsed = now.duration_since(*start);
        if elapsed >= Duration::from_secs(1) {
            self.fps = Some((self.completed - *count) as f64 / elapsed.as_secs_f64());
            self.sample = Some((now, self.completed));
        }
    }

    pub fn flip(&mut self, submission: Option<SubmissionTime>, at: Duration) {
        self.presented += 1;
        self.flip_id = submission.map(|s| s.frame_id);
        self.latency = submission.and_then(|s| at.checked_sub(s.submitted));
        self.interval = self.last_flip.and_then(|last| at.checked_sub(last));
        self.last_flip = Some(at);
    }

    pub fn reset_display(&mut self) {
        self.last_flip = None;
        self.flip_id = None;
        self.interval = None;
        self.latency = None;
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
pub(crate) struct Trace {
    rows: Vec<u8>,
    batches: mpsc::SyncSender<Vec<u8>>,
    writer: thread::JoinHandle<io::Result<()>>,
    failed: bool,
}

impl Trace {
    pub fn create(path: &Path) -> Result<Self> {
        let mut file = File::create_new(path)?;
        let (batches, queue) = mpsc::sync_channel::<Vec<u8>>(8);
        let writer = thread::Builder::new()
            .name("stats-csv".into())
            .spawn(move || {
                for bytes in queue {
                    file.write_all(&bytes)?;
                }
                file.flush()
            })?;
        let mut trace = Self {
            rows: Vec::new(),
            batches,
            writer,
            failed: false,
        };
        writeln!(
            trace.rows,
            "event,at_ns,viewport,frame,layout_ns,list_ns,record_ns,gpu_ns,reasons,redraw_pixels,full_redraw,upload_bytes,copy_bytes,wake,damage_rects,redraw_rects,draw_calls,shm_bytes,scanout_copy_bytes,refresh_millihz,missing_pixels,buffer_damage_pixels,replayed,submit_ns"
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
        // Batch across dispatches. A slow file must never pause the renderer
        // or leave a trace with a valid end marker after losing events.
        if self.rows.len() >= 64 * 1024 {
            if self.failed {
                self.rows.clear();
            } else if let Err(e) = self.batches.try_send(std::mem::take(&mut self.rows)) {
                eprintln!("axial: stopping statistics trace: {e}");
                self.failed = true;
            }
        }
        writeln!(
            self.rows,
            "{event},{},,,,,,,,,,,,{},,,,,,,,,,",
            Self::now(),
            wake.bits()
        )?;
        Ok(())
    }

    // A commit can be replaced before upload or sampled by several views.
    pub fn attachment(&mut self, shm_bytes: Option<u64>, pixels: u64) -> Result<()> {
        let kind = if shm_bytes.is_some() { "shm" } else { "dmabuf" };
        write!(self.rows, "{kind},{},,,,,,,,,,,,,,,,", Self::now())?;
        if let Some(bytes) = shm_bytes {
            write!(self.rows, "{bytes}")?;
        }
        writeln!(self.rows, ",,,,{pixels},,")?;
        Ok(())
    }

    pub fn inspect(
        &mut self,
        id: usize,
        layout: Option<Duration>,
        list: Option<Duration>,
    ) -> Result<()> {
        write!(self.rows, "inspect,{},{id},", Self::now())?;
        for time in [layout, list] {
            write!(self.rows, ",")?;
            if let Some(time) = time {
                write!(self.rows, "{}", time.as_nanos())?;
            }
        }
        writeln!(self.rows, ",,,,,,,,,,,,,,,,,,")?;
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
            self.rows,
            "submit,{},{view},{},",
            time.submitted.as_nanos(),
            time.frame_id
        )?;
        if let Some((layout, list)) = cpu {
            write!(self.rows, "{},{}", layout.as_nanos(), list.as_nanos())?;
        } else {
            write!(self.rows, ",")?;
        }
        write!(
            self.rows,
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
        write!(self.rows, ",")?;
        if let Some(pixels) = time.missing_pixels {
            write!(self.rows, "{pixels}")?;
        }
        writeln!(
            self.rows,
            ",,{},{}",
            u8::from(time.replayed),
            time.submit.as_nanos()
        )?;
        Ok(())
    }

    pub fn complete(&mut self, frame: u64, gpu: Option<Duration>) -> Result<()> {
        write!(self.rows, "gpu,{},,{frame},,,,", Self::now())?;
        if let Some(time) = gpu {
            write!(self.rows, "{}", time.as_nanos())?;
        }
        writeln!(self.rows, ",,,,,,,,,,,,,,,,")?;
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
            self.rows,
            "flip,{},{view},{frame},,,,,,,,,,,,,,,,{refresh_millihz},,,,",
            time.as_nanos()
        )?;
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.event("end", Wake::empty())?;
        // Rendering has stopped. Drain the final batch and report file errors.
        let sent = !self.failed && self.batches.send(self.rows).is_ok();
        drop(self.batches);
        self.writer
            .join()
            .map_err(|_| "statistics writer panicked")??;
        if !sent {
            return Err("statistics trace incomplete: writer queue exhausted".into());
        }
        Ok(())
    }
}

#[test]
fn trace_drains_full_batches_and_the_last_partial_batch_in_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("frames.csv");
    let mut trace = Trace::create(&path)?;
    let ns = Duration::from_nanos;
    trace.attachment(Some(4), 1)?;
    trace.inspect(0, Some(ns(3)), None)?;
    for frame_id in 0..1024 {
        trace.submit(
            1,
            SubmissionTime {
                frame_id,
                submit: ns(7),
                ..Default::default()
            },
            None,
            Damage::WM,
        )?;
        trace.complete(frame_id, None)?;
        trace.flip(1, frame_id, ns(9), 60000)?;
    }
    trace.finish()?;
    let text = std::fs::read_to_string(path)?;
    let mut rows = text.lines();
    let header = rows.next().expect("CSV header");
    let columns = header.split(',').count();
    assert!(rows.clone().all(|r| r.split(',').count() == columns));
    for event in ["start,", "shm,", "inspect,"] {
        assert!(rows.next().is_some_and(|r| r.starts_with(event)));
    }
    for frame in 0..1024 {
        let row = rows.next().expect("submit");
        assert!(row.starts_with(&format!("submit,0,1,{frame},")) && row.ends_with(",7"));
        assert!(rows.next().is_some_and(|r| r.starts_with("gpu,")));
        assert!(rows.next().is_some_and(|r| r.starts_with("flip,")));
    }
    assert!(rows.next().is_some_and(|r| r.starts_with("end,")));
    assert_eq!(rows.next(), None);
    Ok(())
}
