//! Measure a single surface at the terminal benchmark's 30 updates/s, without readback.
use axial_renderer::{
    Composition, Content, DrawItem, DrawMode, RenderTargetId, Renderer, TextureFormat,
};
use std::{
    error::Error,
    sync::mpsc,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requires Vulkan timestamps, run in release mode with --nocapture"]
fn texture_upload_and_redraw_are_independent() -> Result<(), Box<dyn Error>> {
    use TextureFormat::{Argb8888Premultiplied as Argb, Xrgb8888 as Xrgb};
    let target = RenderTargetId::FIRST;
    println!("width,height,case,upload_bytes,redraw_pixels,stage_ns,record_ns,gpu_ns");
    for (w, h) in [(1280, 720), (1920, 1080), (3840, 2160)] {
        let mut gpu = Renderer::new(w, h, None)?;
        gpu.enable_timing()?;
        let (notify, ready) = mpsc::channel();
        gpu.notify_completion(move || notify.send(()).expect("test is running"))?;
        let mut pixels: Vec<_> = (0..w * h)
            .flat_map(|i| (i.wrapping_mul(2654435761) | 0xff000000).to_le_bytes())
            .collect();
        let rect = [0., 0., w as f32, h as f32];
        // Same opaque pixels, with and without alpha. The last two cases
        // change the same 20 rows and only differ in the redraw policy.
        for (name, format, rows, full) in [
            ("resident-xrgb", Xrgb, 0, true),
            ("resident-argb", Argb, 0, true),
            ("upload", Argb, h, false),
            ("strip-full", Argb, 20, true),
            ("strip", Argb, 20, false),
        ] {
            let mut scene = Composition::default();
            let mut image = gpu.upload_texture(w, h, format, &pixels)?;
            let mut times = [Vec::new(), Vec::new(), Vec::new()];
            let bytes = u64::from(w * rows * 4);
            // The strip touches the top edge. Filtering may include the next row.
            let visible = if full { h } else { rows };
            let expected = u64::from(w * visible)..=u64::from(w * (visible + 1).min(h));
            for i in 0..26 {
                let start = Instant::now();
                if rows != 0 {
                    pixels[0] ^= 255;
                    image = gpu.upload_shm(
                        w,
                        h,
                        format,
                        Some((&mut image, &[[0, 0, w, rows]])),
                        |_, dst| Ok(dst.write_copy_of_slice(&pixels[..dst.len()])),
                    )?;
                }
                let staged = if rows == 0 {
                    Duration::ZERO
                } else {
                    start.elapsed()
                };
                let items = [DrawItem::new(rect, Content::Texture(image.clone(), 1.))];
                let mut frame = gpu.prepare(&mut scene, target, &items, None);
                if full {
                    frame.mode = DrawMode::Full;
                }
                gpu.render(frame, 0.)?;
                ready.recv_timeout(Duration::from_secs(3))?;
                let done = gpu.poll_completion()?.expect("signalled frame");
                if i >= 5 {
                    let t = gpu.timing().expect("timing enabled");
                    assert_eq!(t.upload_bytes, bytes, "{name}");
                    assert!(
                        expected.contains(&t.redraw_pixels),
                        "{name}: {} pixels",
                        t.redraw_pixels
                    );
                    times[0].push(staged.as_nanos());
                    times[1].push(t.recording.as_nanos());
                    times[2].push(done.gpu_time.ok_or("no GPU timestamps")?.as_nanos());
                }
                // Keep a busy loop from changing GPU clocks between cases.
                std::thread::sleep((Duration::from_secs(1) / 30).saturating_sub(start.elapsed()));
            }
            let redraw = gpu.timing().expect("timing enabled").redraw_pixels;
            let [stage, record, render] = times.map(|mut v| {
                v.sort_unstable();
                v[v.len() / 2]
            });
            println!("{w},{h},{name},{bytes},{redraw},{stage},{record},{render}");
        }
    }
    Ok(())
}
