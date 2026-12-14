use axial_renderer::{
    Content, DmabufInfo, DrawItem, DrmRenderer, RenderTargetId, Renderer, ShaderId,
};
use axial_wl::{OutputInfo, ScanoutTarget};
use std::{
    path::Path,
    time::{Duration, Instant},
};

use crate::Result;

pub(super) const TARGETS: [RenderTargetId; 2] = [RenderTargetId::FIRST, RenderTargetId::SECOND];

pub(super) fn allocate(info: &OutputInfo, capture: bool) -> Result<(Renderer, [ScanoutTarget; 2])> {
    let (major, minor) = info.device;
    let mode = &info.mode;
    eprintln!(
        "{} on DRM {major}:{minor}, {}×{} at {:.3} Hz, {}",
        info.name,
        mode.width,
        mode.height,
        f64::from(mode.refresh_millihz) / 1000.,
        std::str::from_utf8(&info.format.to_le_bytes())?
    );
    let gpu = DrmRenderer::new(
        mode.width,
        mode.height,
        major,
        minor,
        info.format,
        &info.modifiers,
        capture,
    )?;
    let targets = info.allocate(gpu.modifiers())?;
    let renderer = gpu.bind([export(&targets[0])?, export(&targets[1])?])?;
    Ok((renderer, targets))
}

fn export(bo: &ScanoutTarget) -> Result<DmabufInfo> {
    let fd = std::fs::File::from(bo.fd()?);
    eprintln!(
        "  GBM scanout modifier {:#018x}, pitch {}, offset {}, {} bytes",
        u64::from(bo.modifier()),
        bo.stride_for_plane(0),
        bo.offset(0),
        fd.metadata()?.len()
    );
    Ok(DmabufInfo {
        fd: fd.into(),
        size: [bo.width(), bo.height()],
        format: bo.format() as u32,
        modifier: bo.modifier().into(),
        pitch: bo.stride_for_plane(0),
        offset: bo.offset(0),
    })
}

pub(super) fn add_scanout(
    renderer: &mut Renderer,
    info: &OutputInfo,
) -> Result<([RenderTargetId; 2], [ScanoutTarget; 2])> {
    let modifiers: Vec<_> = renderer
        .scanout_modifiers()
        .iter()
        .copied()
        .filter(|m| info.modifiers.contains(m))
        .collect();
    let targets = info.allocate(&modifiers)?;
    let ids = renderer.add_scanout([export(&targets[0])?, export(&targets[1])?])?;
    Ok((ids, targets))
}

/// Check scanout allocation, DMA-BUF import, rendering and DRM framebuffer creation.
/// Does not acquire a desktop session or issue a display commit.
pub fn probe(path: &Path, name: Option<&str>, hz: Option<u32>) -> Result<()> {
    let mut gpu = None;
    axial_wl::probe_scanout(path, name, hz, |info| {
        let (mut renderer, targets) = allocate(info, true)?;
        let (w, h) = (info.mode.width as usize, info.mode.height as usize);
        // Visit both allocation and subsequent acquisition paths on each target.
        for (step, id) in TARGETS.into_iter().cycle().take(4).enumerate() {
            if step < 2 {
                renderer.render(id, &[], 0.)?;
            } else {
                let mark = DrawItem {
                    rect: [0., 0., (w / 3) as f32, (h / 2) as f32],
                    transition: None,
                    uv: [[0.; 2]; 4],
                    shader: ShaderId::DEFAULT,
                    parameters: [0.; 4],
                    content: Content::Solid(if step == 2 {
                        [1., 0., 0., 1.]
                    } else {
                        [0., 1., 0., 1.]
                    }),
                };
                renderer.render_with_readback(id, &[mark], 0.)?;
            }
            let start = Instant::now();
            let frame = loop {
                if let Some(frame) = renderer.poll_completion()? {
                    break frame;
                }
                if start.elapsed() > Duration::from_secs(5) {
                    return Err("GPU timeout during DMA-BUF probe".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            if step >= 2 {
                let image = frame.readback.ok_or("missing scanout readback")?;
                let color = if step == 2 {
                    [0, 0, 255, 255]
                } else {
                    [0, 255, 0, 255]
                };
                let mismatch = renderer.with_readback(image, |_, bytes| {
                    let pixels = bytes.as_chunks::<4>().0;
                    bytes.len() != w * h * 4
                        || pixels.chunks_exact(w).enumerate().any(|(y, row)| {
                            let (left, right) = row.split_at(if y < h / 2 { w / 3 } else { 0 });
                            left.iter().any(|p| *p != color)
                                || right.iter().any(|p| *p != [0, 0, 0, 255])
                        })
                })?;
                if mismatch {
                    return Err("scanout readback mismatch".into());
                }
            }
        }
        gpu = Some(renderer);
        Ok(targets)
    })?;
    eprintln!(
        "Both scanout readbacks matched and DRM framebuffers registered. No display commit was requested."
    );
    Ok(())
}
