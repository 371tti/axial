use axial_renderer::{DmabufInfo, DrmRenderer, RenderTargetId, Renderer};
use axial_wl::{OutputInfo, ScanoutTarget};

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

pub(super) fn export(bo: &ScanoutTarget) -> Result<DmabufInfo> {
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
