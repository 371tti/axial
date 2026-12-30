use std::time::Duration;

use super::Frame;
use axial_management::{FrameStats, StatsSample};

use crate::desktop::Damage;

#[derive(Default)]
pub(crate) struct Sample {
    frames: u64,
    layout: Duration,
    list: Duration,
    record: Duration,
    submit: Duration,
    gpu: Vec<Duration>,
    redraw: f64,
    draw_calls: usize,
    replayed: u64,
    upload_bytes: u64,
    copy_bytes: u64,
    reasons: Damage,
}

impl Sample {
    pub fn record(&mut self, frame: &Frame) {
        let Frame {
            submission: time,
            gpu,
            layout,
            list,
            reasons,
            size: [width, height],
        } = *frame;
        self.frames += 1;
        self.layout += layout;
        self.list += list;
        self.record += time.recording;
        self.submit += time.submit;
        if let Some(duration) = gpu {
            self.gpu.push(duration);
        }
        self.redraw += time.redraw_pixels as f64 / (f64::from(width) * f64::from(height));
        self.draw_calls += time.draw_calls;
        self.replayed += u64::from(time.replayed);
        self.upload_bytes += time.upload_bytes;
        self.copy_bytes += time.copy_bytes + time.scanout_copy_bytes;
        self.reasons |= reasons;
    }

    pub fn finish(mut self, elapsed: Duration) -> StatsSample {
        let frames = self.frames;
        let timing = (frames > 0).then(|| {
            let ms = |time: Duration| time.as_secs_f64() * 1000.;
            let n = self.gpu.len();
            let (gpu_ms, gpu_p95_ms) = if n == 0 {
                (None, None)
            } else {
                let avg = ms(self.gpu.iter().sum()) / n as f64;
                // Same nearest rank as the CSV benchmark report.
                let (_, p95, _) = self.gpu.select_nth_unstable((n * 95 - 1) / 100);
                (Some(avg), Some(ms(*p95)))
            };
            let count = frames as f64;
            FrameStats {
                layout_ms: ms(self.layout) / count,
                list_ms: ms(self.list) / count,
                record_ms: ms(self.record) / count,
                submit_ms: ms(self.submit) / count,
                gpu_ms,
                gpu_p95_ms,
                redraw_percent: self.redraw * 100. / count,
                draw_calls: self.draw_calls as f64 / count,
                replayed: self.replayed,
                upload_bytes: self.upload_bytes,
                copy_bytes: self.copy_bytes,
                reasons: self.reasons.iter_names().map(|(s, _)| s.into()).collect(),
            }
        });
        StatsSample {
            seconds: elapsed.as_secs_f64(),
            frames,
            timing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_renderer::SubmissionTime;

    #[test]
    fn missing_gpu_queries_do_not_dilute_the_mean_or_shift_the_rank() {
        let mut sample = Sample::default();
        let ms = Duration::from_millis;
        for i in (0..=20).rev() {
            sample.record(&Frame {
                submission: SubmissionTime::default(),
                gpu: (i != 0).then(|| ms(i)),
                layout: ms(i),
                list: ms(0),
                reasons: Damage::SURFACE,
                size: [8, 8],
            });
        }
        let interval = std::mem::take(&mut sample).finish(ms(1250));
        assert_eq!((interval.seconds, interval.frames), (1.25, 21));
        let t = interval.timing.expect("completed frames");
        assert_eq!(t.layout_ms, 10.);
        assert_eq!((t.gpu_ms, t.gpu_p95_ms), (Some(10.5), Some(19.)));

        let idle = std::mem::take(&mut sample).finish(ms(1000));
        assert_eq!(idle.frames, 0);
        assert!(idle.timing.is_none());
        sample.record(&Frame {
            submission: SubmissionTime::default(),
            gpu: None,
            layout: ms(0),
            list: ms(0),
            reasons: Damage::WM,
            size: [8, 8],
        });
        let next = sample.finish(ms(1000)).timing.expect("one frame");
        assert_eq!((next.gpu_ms, next.gpu_p95_ms), (None, None));
        assert_eq!(next.reasons, ["WM"]);
    }

    #[test]
    fn resize_preserves_per_frame_redraw_fractions_and_transfer_totals() {
        let mut sample = Sample::default();
        let first = SubmissionTime {
            redraw_pixels: 64,
            draw_calls: 1,
            replayed: true,
            ..Default::default()
        };
        let second = SubmissionTime {
            redraw_pixels: 64,
            draw_calls: 3,
            upload_bytes: 16,
            copy_bytes: 32,
            scanout_copy_bytes: 64,
            ..Default::default()
        };
        let mut frame = Frame {
            submission: first,
            gpu: None,
            layout: Duration::ZERO,
            list: Duration::ZERO,
            reasons: Damage::WM,
            size: [8, 8],
        };
        sample.record(&frame);
        frame.submission = second;
        frame.reasons = Damage::CAPTURE;
        frame.size = [16, 8];
        sample.record(&frame);
        let t = sample
            .finish(Duration::from_secs(1))
            .timing
            .expect("frames");
        assert_eq!((t.redraw_percent, t.draw_calls), (75., 2.));
        assert_eq!((t.replayed, t.upload_bytes, t.copy_bytes), (1, 16, 96));
        assert_eq!(t.reasons, ["WM", "CAPTURE"]);
    }
}
