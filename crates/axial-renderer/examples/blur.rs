//! Offscreen GPU timestamps, including backdrop copies and compositing. No readback.
use axial_renderer::{Composition, Content, DrawItem, RenderTargetId, Renderer, TextureFormat};
use std::{error::Error, path::Path, time::Duration};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let node = args
        .next()
        .ok_or("usage: blur /dev/dri/renderD... <radius> ...")?;
    let mut renderer = Renderer::new(3840, 2160, Some(Path::new(&node)))?;
    renderer.enable_timing()?;
    let target = RenderTargetId::FIRST;
    let mut state = Composition::default();
    let pixels: Vec<_> = (0u32..3840 * 2160)
        .flat_map(|i| i.wrapping_mul(2654435761).to_le_bytes())
        .collect();
    let bg = renderer.upload_texture(3840, 2160, TextureFormat::Xrgb8888, &pixels)?;
    let full = [0., 0., 3840., 2160.];
    for radius in args {
        let radius = radius.parse()?;
        for (name, rect) in [("panel", [400., 12., 3040., 64.]), ("full", full)] {
            let items = [
                DrawItem::new(full, Content::Texture(bg.clone(), 1.)),
                DrawItem::new(rect, Content::Blur([rect].into(), radius)),
            ];
            let mut samples = vec![];
            for i in 0..120 {
                renderer.invalidate(target);
                renderer.render(renderer.prepare(&mut state, target, &items, None), 0.)?;
                let frame = loop {
                    if let Some(frame) = renderer.poll_completion()? {
                        break frame;
                    }
                    std::thread::sleep(Duration::from_micros(50));
                };
                if i >= 20 {
                    samples.push(frame.gpu_time.ok_or("GPU timestamps unavailable")?);
                }
            }
            samples.sort_unstable();
            println!(
                "{name} {radius}px p50={:?} p95={:?}",
                samples[49], samples[94]
            );
        }
    }
    Ok(())
}
