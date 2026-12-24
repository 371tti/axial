use axial_renderer::{
    Content, DmabufInfo, DrawItem, DrmRenderer, Gpu, RenderTargetId, Renderer, ShaderId,
};
use axial_wl::{KmsDevice, KmsOutput, OutputInfo, OutputMode, ScanoutBuffers, ScanoutTarget};
use nix::libc::{dev_t, major, minor};
use smithay::backend::{session::libseat::LibSeatSession, udev::UdevBackend};
use std::{
    cmp::Reverse,
    os::unix::fs::MetadataExt,
    path::Path,
    time::{Duration, Instant},
};

use crate::{Options, Result};

pub(super) const TARGETS: [RenderTargetId; 2] = [RenderTargetId::FIRST, RenderTargetId::SECOND];

fn sysfs(id: dev_t) -> std::path::PathBuf {
    format!("/sys/dev/char/{}:{}", major(id), minor(id)).into()
}

// Connector status is only a ranking hint. Atomic KMS makes the final decision.
fn connected(id: dev_t) -> Vec<String> {
    let mut ports = Vec::new();
    if let Ok(entries) = std::fs::read_dir(sysfs(id)) {
        for entry in entries.flatten() {
            if let Some((_, name)) = entry.file_name().to_string_lossy().split_once('-')
                && std::fs::read_to_string(entry.path().join("status"))
                    .is_ok_and(|s| s.trim() == "connected")
            {
                ports.push(name.to_owned());
            }
        }
    }
    ports.sort();
    ports
}

pub fn list_gpus() -> Result<()> {
    let node = |id: Option<dev_t>| {
        let Some(id) = id else { return "-".into() };
        sysfs(id)
            .read_link()
            .ok()
            .and_then(|p| {
                p.file_name()
                    .map(|n| format!("/dev/dri/{}", n.to_string_lossy()))
            })
            .unwrap_or_else(|| format!("{}:{}", major(id), minor(id)))
    };
    for gpu in Gpu::enumerate(None)? {
        println!(
            "{}  card={}  render={}  DMA-BUF={}",
            gpu.name(),
            node(gpu.primary()),
            node(gpu.render_node()),
            gpu.supports_dmabuf_import()
        );
    }
    // Display-only cards need not appear in the Vulkan enumeration.
    let mut cards = std::fs::read_dir("/dev/dri")?.collect::<std::io::Result<Vec<_>>>()?;
    cards.sort_by_key(|e| e.file_name());
    for card in cards {
        if card.file_name().to_string_lossy().starts_with("card") {
            let ports = connected(card.metadata()?.rdev());
            println!("{}  connected={ports:?}", card.path().display());
        }
    }
    Ok(())
}

pub(super) fn display_gpus(node: Option<&Path>) -> Result<Vec<Gpu>> {
    let mut gpus = Gpu::enumerate(node)?;
    gpus.retain(|g| {
        g.supports_dmabuf_import() && (g.primary().is_some() || g.render_node().is_some())
    });
    if gpus.is_empty() {
        return Err("no selected Vulkan GPU exposes a DRM node and DMA-BUF import".into());
    }
    Ok(gpus)
}

// Prefer requested connectors, then a connected local card. An idle GPU
// with no attached outputs can still supply buffers to a display-only card.
fn preference(
    ports: &[String],
    requested: &[&str],
    local: bool,
) -> (usize, bool, bool, Reverse<usize>) {
    let missing = requested
        .iter()
        .filter(|name| !ports.iter().any(|p| p == **name))
        .count();
    (missing, ports.is_empty(), !local, Reverse(ports.len()))
}

fn select<'a, T>(
    gpus: &[Gpu],
    cards: impl IntoIterator<Item = (dev_t, &'a Path)>,
    requested: &[&str],
    attempt: impl Fn(&Gpu, &Path) -> Result<T>,
) -> Result<T> {
    let mut pairs = Vec::new();
    for (id, path) in cards {
        let ports = connected(id);
        for gpu in gpus {
            let rank = preference(&ports, requested, gpu.primary() == Some(id));
            pairs.push((rank, id, gpu, path));
        }
    }
    if pairs.is_empty() {
        return Err("no DRM cards on this seat".into());
    }
    pairs.sort_by_key(|&(rank, id, ..)| (rank, id));
    let mut errors = Vec::new();
    for (_, _, gpu, path) in pairs {
        match attempt(gpu, path) {
            Ok(output) => {
                for error in errors {
                    eprintln!("Axial skipped GPU/output pair: {error}");
                }
                return Ok(output);
            }
            Err(e) => errors.push(format!("{} → {}: {e}", gpu.name(), path.display())),
        }
    }
    Err(format!("no usable GPU/output pair ({})", errors.join("; ")).into())
}

pub(super) fn open(
    gpus: &[Gpu],
    session: &LibSeatSession,
    devices: &UdevBackend,
    options: &Options,
) -> Result<(String, OutputMode, Renderer, KmsOutput)> {
    let name = options.output.as_deref();
    let requested: Vec<_> = name
        .into_iter()
        .chain(options.secondary.iter().map(|(p, ..)| p.as_str()))
        .collect();
    select(gpus, devices.device_list(), &requested, |gpu, path| {
        let device = KmsDevice::open(session, path, name, options.hz)?;
        let info = device.info();
        let (renderer, buffers) = allocate(gpu, info, options.capture || options.screencopy)?;
        Ok((
            format!("{}-Viewport", info.name),
            info.mode,
            renderer,
            device.bind(buffers)?,
        ))
    })
}

fn allocate(gpu: &Gpu, info: &OutputInfo, capture: bool) -> Result<(Renderer, ScanoutBuffers)> {
    let mode = &info.mode;
    const LINEAR: u64 = 0;
    let (modifiers, source) = if gpu.primary() == Some(info.device) {
        (info.modifiers.as_slice(), None)
    } else {
        if !info.modifiers.contains(&LINEAR) {
            return Err("display plane does not advertise LINEAR for cross-GPU scanout".into());
        }
        let node = gpu
            .render_node()
            .ok_or("cross-GPU scanout requires a DRM render node")?;
        (&[LINEAR][..], Some(node))
    };
    let device = DrmRenderer::new(
        gpu,
        mode.width,
        mode.height,
        info.format,
        modifiers,
        capture,
    )?;
    let buffers = info.allocate(device.modifiers(), source)?;
    let [first, second] = &buffers.targets;
    let renderer = device.bind([export(first)?, export(second)?])?;
    eprintln!(
        "Axial KMS: {} {}x{} @ {} mHz on DRM {}:{} via {} ({})",
        info.name,
        mode.width,
        mode.height,
        mode.refresh_millihz,
        major(info.device),
        minor(info.device),
        gpu.name(),
        if source.is_some() {
            "DRM PRIME"
        } else {
            "local"
        }
    );
    Ok((renderer, buffers))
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

/// Check scanout allocation, DMA-BUF import, rendering and DRM framebuffer creation.
/// Does not acquire a desktop session or issue a display commit.
pub fn probe(path: &Path, node: Option<&Path>, name: Option<&str>, hz: Option<u32>) -> Result<()> {
    let gpus = display_gpus(node)?;
    let card = path
        .metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?
        .rdev();
    select(&gpus, [(card, path)], name.as_slice(), |gpu, path| {
        axial_wl::probe_scanout(path, name, hz, |info| {
            let (mut renderer, buffers) = allocate(gpu, info, true)?;
            check_scanout(&mut renderer, info.mode)?;
            Ok(buffers)
        })
    })?;
    eprintln!(
        "Both scanout readbacks matched and DRM framebuffers registered. No display commit was requested."
    );
    Ok(())
}

fn check_scanout(renderer: &mut Renderer, mode: OutputMode) -> Result<()> {
    let (w, h) = (mode.width as usize, mode.height as usize);
    let mut scene = axial_renderer::Composition::default();
    // Visit both allocation and subsequent acquisition paths on each target.
    for (step, id) in TARGETS.into_iter().cycle().take(4).enumerate() {
        if step < 2 {
            renderer.render(scene.prepare(renderer, id, &[], None), 0.)?;
        } else {
            let mark = DrawItem {
                clip: None,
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
            renderer.read_regions(scene.prepare(renderer, id, &[mark], None), 0., None)?;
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
            let mismatch = renderer.with_readback(image, |_, parts| {
                let bytes = &parts[0].1;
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::preference;

    #[test]
    fn connected_outputs_take_priority_over_local_rendering() {
        let internal = ["eDP-1".to_owned()];
        let external = ["DP-1".to_owned(), "DP-2".to_owned()];
        assert!(preference(&external, &[], false) < preference(&[], &[], true));
        assert!(preference(&internal, &[], true) < preference(&external, &[], false));
        let requested = ["DP-1", "DP-2"];
        assert!(
            preference(&external, &requested, false) < preference(&external[..1], &requested, true)
        );
    }
}
