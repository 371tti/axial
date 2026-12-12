use axial_renderer::{RenderTargetId, Renderer};
use axial_wl::{OutputInfo, ScanoutTarget};
use std::{
    path::Path,
    time::{Duration, Instant},
};

use crate::Result;

pub(super) const TARGETS: [RenderTargetId; 2] = [RenderTargetId::FIRST, RenderTargetId::SECOND];

pub(super) fn allocate(info: &OutputInfo) -> Result<(Renderer, [ScanoutTarget; 2])> {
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
    let renderer = Renderer::new_for_drm(
        mode.width,
        mode.height,
        major,
        minor,
        info.format,
        &info.modifiers,
    )?;
    let export = |id| -> Result<ScanoutTarget> {
        let t = renderer.export_target(id)?;
        eprintln!(
            "  {id:?} modifier {:#018x}, pitch {}, offset {}",
            t.modifier, t.pitch, t.offset
        );
        Ok(ScanoutTarget {
            fd: t.fd,
            size: t.size,
            format: t.format,
            modifier: t.modifier,
            pitch: t.pitch,
            offset: t.offset,
        })
    };
    let [a, b] = TARGETS.map(export);
    let targets = [a?, b?];
    Ok((renderer, targets))
}

/// Check DMA-BUF negotiation, rendering, export and DRM framebuffer creation.
/// Does not acquire a desktop session or issue a display commit.
pub fn probe(path: &Path, name: Option<&str>, hz: Option<u32>) -> Result<()> {
    let mut gpu = None;
    axial_wl::probe_scanout(path, name, hz, |info| {
        let (mut renderer, targets) = allocate(info)?;
        // Visit both allocation and subsequent acquisition paths on each target.
        for id in TARGETS.into_iter().cycle().take(4) {
            renderer.render(id, &[], 0.)?;
            let start = Instant::now();
            while renderer.poll_completion()?.is_none() {
                if start.elapsed() > Duration::from_secs(5) {
                    return Err("GPU timeout during DMA-BUF probe".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        gpu = Some(renderer);
        Ok(targets)
    })?;
    eprintln!("Both DRM framebuffers registered. No display commit was requested.");
    Ok(())
}
