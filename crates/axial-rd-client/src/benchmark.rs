use std::time::{Duration, Instant};

pub struct Measurement {
    duration: Duration,
    frames: Vec<Instant>,
}

impl Measurement {
    pub fn new(seconds: u32) -> Self {
        eprintln!("初回表示から {seconds} 秒間計測します。Ctrl+Shift+Esc で中止できます。");
        Self {
            duration: Duration::from_secs(seconds.into()),
            frames: Vec::new(),
        }
    }

    pub fn present(&mut self) {
        self.frames.push(Instant::now());
    }

    pub fn elapsed_if_finished(&self) -> Option<Duration> {
        let elapsed = self.frames.first()?.elapsed();
        (elapsed >= self.duration).then_some(elapsed)
    }

    pub fn report(
        &self,
        elapsed: Duration,
        options: &crate::cli::Options,
        w: u32,
        h: u32,
        kbps: u32,
    ) -> Result<(), &'static str> {
        let crate::cli::Options {
            ref addr, fps, gop, ..
        } = *options;
        let mut intervals: Vec<_> = self.frames.windows(2).map(|p| p[1] - p[0]).collect();
        intervals.sort_unstable();
        let n = intervals.len();
        if n == 0 {
            return Err("初回表示後のフレームが届きませんでした");
        }
        let rate = n as f64 / elapsed.as_secs_f64();
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!("\n  ◆ 表示ベンチマーク  ·  {addr}  ·  {w}×{h}  ·  {kbps} kbps  ·  GOP {gop}");
        println!(
            "  表示 FPS     {rate:.1} / 目標 {fps}  （{n} フレーム / {:.2} 秒）",
            elapsed.as_secs_f64()
        );
        println!(
            "  表示間隔     目標 {:.2} ms  ·  p95 {:.2} ms  ·  最大 {:.2} ms",
            1000.0 / fps as f64,
            ms(intervals[(95 * n).div_ceil(100) - 1]),
            ms(intervals[n - 1])
        );
        let tail = elapsed.saturating_sub(self.frames[n] - self.frames[0]);
        if tail > intervals[n - 1] {
            println!("  最終フレームから計測終了まで {:.2} ms 更新なし", ms(tail));
        }
        println!("  p95 は表示間隔の 95% が収まる時間です。通信遅延は測定していません。\n");
        Ok(())
    }
}
