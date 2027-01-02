use axial_config::display::{DisplayChoice, DisplayChoices, GpuChoice};
use axial_renderer::{
    Content, DmabufInfo, DrawItem, Gpu, RenderTargetId, Renderer, ScanoutPair, ScanoutUsage,
    drm_sysfs,
};
use axial_wl::{
    Connector, KmsDevice, KmsOutput, OutputInfo, OutputMode, ScanoutBuffers, ScanoutPath,
    ScanoutTarget,
};
use nix::libc::{dev_t, major, minor};
use smithay::backend::{session::libseat::LibSeatSession, udev::UdevBackend};
use std::{
    collections::HashMap,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use crate::{Options, Result};

pub(super) const TARGETS: [RenderTargetId; 2] = [RenderTargetId::FIRST, RenderTargetId::SECOND];

fn node_path(id: dev_t) -> Option<PathBuf> {
    let link = drm_sysfs(id).read_link().ok()?;
    Some(Path::new("/dev/dri").join(link.file_name()?))
}

pub fn display_choices() -> DisplayChoices {
    let ports = Connector::list().map_err(|e| e.to_string());
    let gpus = gpu_choices(ports.as_deref().unwrap_or_default()).map_err(|e| e.to_string());
    let ports = ports.map(|ports| {
        ports
            .into_iter()
            .map(|port| DisplayChoice {
                mode: port
                    .mode(None)
                    .map(|m| [m.width, m.height, m.refresh_millihz])
                    .map_err(|e| e.to_string()),
                refresh_rates: port.refresh_rates(),
                name: port.name,
                qualified: port.qualified,
            })
            .collect()
    });
    DisplayChoices { ports, gpus }
}

fn gpu_choices(ports: &[Connector]) -> Result<Vec<GpuChoice>> {
    // Prefer a persistent symlink even when DRM numbering changes at boot.
    let mut links = HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/dev/dri/by-path") {
        for entry in entries.flatten() {
            if let Ok(device) = entry.path().metadata() {
                links.insert(device.rdev(), entry.path());
            }
        }
    }
    let mut choices = Vec::new();
    for gpu in display_gpus(None)? {
        let nodes = [gpu.render_node(), gpu.primary()];
        let ids = nodes.into_iter().flatten();
        let path = ids
            .clone()
            .find_map(|id| links.get(&id).cloned())
            .or_else(|| ids.filter_map(node_path).find(|p| p.exists()));
        if let Some(path) = path {
            choices.push(GpuChoice {
                name: gpu.name().into(),
                description: gpu.description(),
                ports: ports
                    .iter()
                    .filter(|p| Some(p.device) == gpu.primary())
                    .map(|p| p.qualified.clone())
                    .collect(),
                path,
                nodes,
            });
        }
    }
    if choices.is_empty() {
        return Err("No accessible DRM nodes for Vulkan GPUs".into());
    }
    Ok(choices)
}

pub fn list_gpus() -> Result<()> {
    let node = |id: Option<dev_t>| {
        let Some(id) = id else { return "-".into() };
        node_path(id)
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| format!("{}:{}", major(id), minor(id)))
    };
    for gpu in Gpu::enumerate(None)? {
        println!(
            "{}  {}  card={}  render={}  DMA-BUF={}",
            gpu.name(),
            gpu.description(),
            node(gpu.primary()),
            node(gpu.render_node()),
            gpu.supports_dmabuf_import()
        );
    }
    // Display-only cards need not appear in the Vulkan enumeration.
    for port in Connector::list()? {
        match port.mode(None) {
            Ok(m) => println!(
                "{}  {}-Viewport  auto={}x{}@{:.2}  subpixel={:?}  preferred-resolution Hz={:?}",
                port.qualified,
                port.name,
                m.width,
                m.height,
                f64::from(m.refresh_millihz) / 1000.,
                m.subpixel,
                port.refresh_rates()
            ),
            Err(e) => eprintln!("{}: {e}", port.qualified),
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

pub use axial_config::OutputConfig;

pub(super) struct Display {
    pub name: String,
    pub mode: OutputMode,
    pub targets: [RenderTargetId; 2],
    pub origin: Option<[i64; 2]>,
}

fn routes(gpu: &Gpu, card: dev_t) -> impl Iterator<Item = ScanoutPath> + use<> {
    use ScanoutPath::*;
    if gpu.primary() == Some(card) {
        [Some(Local), None]
    } else {
        [gpu.render_node().map(Prime), Some(Copy)]
    }
    .into_iter()
    .flatten()
}

// A proxy for full-frame transfer load, not measured DMA traffic.
fn transfer_cost(primary: Option<dev_t>, modes: &[(dev_t, OutputMode)]) -> u128 {
    modes
        .iter()
        .filter(|(card, _)| Some(*card) != primary)
        .map(|(_, m)| u128::from(m.width) * u128::from(m.height) * u128::from(m.refresh_millihz))
        .sum()
}

pub(super) fn open(
    gpus: &[Gpu],
    session: &LibSeatSession,
    devices: &UdevBackend,
    options: &Options,
) -> Result<(Renderer, KmsOutput, Vec<Display>)> {
    let mut nodes: Vec<_> = devices.device_list().collect();
    nodes.sort_by_key(|&(id, _)| id);
    let mut devices = Vec::new();
    for (_, path) in nodes {
        match KmsDevice::open(session, path) {
            Ok(card) => devices.push(card),
            Err(e) => eprintln!("axial: skipping {}: {e}", path.display()),
        }
    }
    let devices: Rc<[_]> = devices.into();
    let open_kms = || KmsOutput::new(devices.clone(), options.subpixel.clone());
    let ports = open_kms().connectors()?;
    if ports.is_empty() {
        return Err("no connected monitors on usable DRM cards".into());
    }
    let find = |name: &str| {
        ports.iter().find(|p| p.matches(name)).ok_or_else(|| {
            format!(
                "unknown or ambiguous connector {name}, available: {}",
                ports
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
    };
    let primary = options
        .output
        .as_ref()
        .map(|o| find(&o.connector))
        .transpose()?;
    let primary_hz = options
        .hz
        .or_else(|| options.output.as_ref()?.hz.map(Into::into));
    let mut requested = Vec::new();
    for output in &options.secondary {
        let port = find(&output.connector)?;
        if primary.is_some_and(|p| p.name == port.name)
            || requested
                .iter()
                .any(|(p, _, _): &(&Connector, _, _)| p.name == port.name)
        {
            return Err(format!("duplicate connector {}", port.qualified).into());
        }
        requested.push((port, output.hz.map(u32::from), output.origin));
    }
    let auto = options.auto_outputs();
    let candidates: Vec<_> = ports
        .iter()
        .filter(|p| {
            primary.is_none_or(|first| first.name == p.name)
                && !requested.iter().any(|(s, _, _)| s.name == p.name)
        })
        .collect();
    if candidates.is_empty() {
        return Err("no connector available for the primary output".into());
    }
    let mut modes = Vec::new();
    for &(port, hz, _) in &requested {
        modes.push((port.device, port.mode(hz)?));
    }
    if auto || primary.is_some() {
        modes.extend(
            candidates
                .iter()
                .filter_map(|p| Some((p.device, p.mode(primary_hz).ok()?))),
        );
    }
    let mut ranked: Vec<_> = gpus.iter().collect();
    ranked.sort_by_key(|gpu| {
        (
            transfer_cost(gpu.primary(), &modes),
            !candidates.iter().any(|p| Some(p.device) == gpu.primary()),
        )
    });

    // TEST_ONLY never changes the active display. Keep the most complete
    // automatic set until a renderer succeeds on every requested connector.
    let expected = if auto {
        ports.len()
    } else {
        1 + requested.len()
    };
    let mut best = None;
    let mut errors = Vec::new();
    for gpu in ranked {
        let mut renderer = match Renderer::for_display(gpu) {
            Ok(renderer) => renderer,
            Err(e) => {
                errors.push(format!("{}: {e}", gpu.name()));
                continue;
            }
        };
        let mut kms = open_kms();
        let mut displays = Vec::new();
        let mut ordered = candidates.clone();
        ordered.sort_by_key(|p| Some(p.device) != gpu.primary());
        let mut attach = |port: &Connector, hz, origin| -> Result<Option<Display>> {
            match add(
                &mut renderer,
                &mut kms,
                port,
                hz,
                origin,
                options.capture || options.screencopy,
            ) {
                Ok(display) => Ok(Some(display)),
                Err(e) if axial_renderer::is_device_lost(e.as_ref()) => Err(e),
                Err(e) => {
                    errors.push(format!("{} → {}: {e}", gpu.name(), port.qualified));
                    Ok(None)
                }
            }
        };
        for port in ordered {
            if let Some(display) = attach(
                port,
                primary_hz,
                options.output.as_ref().and_then(|o| o.origin),
            )? {
                displays.push(display);
                if !auto {
                    break;
                }
            }
        }
        if displays.is_empty() {
            continue;
        }
        for &(port, hz, origin) in &requested {
            if let Some(display) = attach(port, hz, origin)? {
                displays.push(display);
            }
        }
        if displays.len() == expected {
            best = Some((renderer, kms, displays));
            break;
        }
        if auto
            && best
                .as_ref()
                .is_none_or(|(_, _, old)| displays.len() > old.len())
        {
            best = Some((renderer, kms, displays));
        }
    }
    let display =
        best.ok_or_else(|| format!("no usable display configuration ({})", errors.join("; ")))?;
    let gpu = display.0.display_gpu();
    log::info!(target: "axial.startup", "KMS renderer: {} render={:?}",
        gpu.name(), gpu.render_node().map(|d| (major(d), minor(d))));
    for error in errors {
        crate::diagnostics::warn(format_args!("skipped GPU/output pair: {error}"));
    }
    Ok(display)
}

pub(super) fn add(
    renderer: &mut Renderer,
    kms: &mut KmsOutput,
    port: &Connector,
    hz: Option<u32>,
    origin: Option<[i64; 2]>,
    readable: bool,
) -> Result<Display> {
    let mut errors = Vec::new();
    for path in routes(renderer.display_gpu(), port.device) {
        match kms.add_output(port, hz, |info| allocate(renderer, info, path, readable)) {
            Ok((mode, pair)) => {
                for error in errors {
                    eprintln!("axial: {}: {error}", port.name);
                }
                return Ok(Display {
                    name: format!("{}-Viewport", port.name),
                    mode,
                    targets: renderer.add_scanout(pair),
                    origin,
                });
            }
            Err(e) if axial_renderer::is_device_lost(e.as_ref()) => return Err(e),
            Err(e) => errors.push(format!("{path}: {e}")),
        }
    }
    Err(errors.join("; ").into())
}

pub(super) fn allocate(
    renderer: &Renderer,
    info: &OutputInfo,
    route: ScanoutPath,
    capture: bool,
) -> Result<(ScanoutBuffers, ScanoutPair)> {
    let mode = &info.mode;
    const LINEAR: u64 = 0;
    let modifiers = if route == ScanoutPath::Local {
        info.modifiers.as_slice()
    } else if info.modifiers.contains(&LINEAR) {
        &[LINEAR]
    } else {
        return Err("display plane does not advertise LINEAR for cross-GPU scanout".into());
    };
    let usage = match route {
        ScanoutPath::Copy => ScanoutUsage::Copy,
        _ if capture => ScanoutUsage::Readable,
        _ => ScanoutUsage::Direct,
    };
    eprintln!(
        "Axial KMS: testing {} {}x{} @ {} mHz on DRM {}:{} via {} ({route})",
        info.name,
        mode.width,
        mode.height,
        mode.refresh_millihz,
        major(info.device),
        minor(info.device),
        renderer.display_gpu().name(),
    );
    renderer.prepare_scanout(
        [mode.width, mode.height],
        info.format,
        modifiers,
        usage,
        |common| {
            let buffers = info.allocate(common, route)?;
            let [first, second] = &buffers.targets;
            let descriptors = [export(first)?, export(second)?];
            log::info!(target: "axial.report",
                "KMS {} DRM {}:{} via {route} GBM modifier={:#018x} pitch={} offset={}",
                info.name, major(info.device), minor(info.device), descriptors[0].modifier,
                descriptors[0].pitch, descriptors[0].offset);
            Ok((buffers, descriptors))
        },
    )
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
    let mut choices: Vec<_> = gpus
        .iter()
        .flat_map(|gpu| routes(gpu, card).map(move |route| (gpu, route)))
        .collect();
    choices.sort_by_key(|&(_, route)| match route {
        ScanoutPath::Local => 0,
        ScanoutPath::Prime(_) => 1,
        ScanoutPath::Copy => 2,
    });
    let mut errors = Vec::new();
    for (gpu, route) in choices {
        let result = axial_wl::probe_scanout(path, name, hz, |info| {
            let mut renderer = Renderer::for_display(gpu)?;
            let (buffers, pair) = allocate(&renderer, info, route, true)?;
            renderer.add_scanout(pair);
            check_scanout(
                &mut renderer,
                info.mode,
                (route == ScanoutPath::Copy).then_some(&buffers.targets),
            )?;
            Ok(buffers)
        });
        match result {
            Ok(()) => {
                eprintln!(
                    "Both scanout readbacks matched and DRM framebuffers registered. No display commit was requested."
                );
                return Ok(());
            }
            Err(e) => errors.push(format!("{} ({route}): {e}", gpu.name())),
        }
    }
    Err(errors.join("; ").into())
}

fn check_scanout(
    renderer: &mut Renderer,
    mode: OutputMode,
    copies: Option<&[ScanoutTarget; 2]>,
) -> Result<()> {
    let (w, h) = (mode.width as usize, mode.height as usize);
    let mut scene = axial_renderer::Composition::default();
    // Visit both allocation and subsequent acquisition paths on each target.
    for (step, id) in TARGETS.into_iter().cycle().take(4).enumerate() {
        if step < 2 {
            renderer.render(renderer.prepare(&mut scene, id, &[], None), 0.)?;
        } else {
            let mark = DrawItem::new(
                [0., 0., (w / 3) as f32, (h / 2) as f32],
                Content::Solid(if step == 2 {
                    [1., 0., 0., 1.]
                } else {
                    [0., 1., 0., 1.]
                }),
            );
            renderer.read_regions(renderer.prepare(&mut scene, id, &[mark], None), 0., None)?;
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
            let matches = |bytes: &[u8], stride: usize| {
                stride >= w * 4
                    && bytes.len() >= h * stride
                    && bytes
                        .chunks_exact(stride)
                        .take(h)
                        .enumerate()
                        .all(|(y, row)| {
                            let (left, right) = row[..w * 4]
                                .as_chunks::<4>()
                                .0
                                .split_at(if y < h / 2 { w / 3 } else { 0 });
                            left.iter().all(|p| *p == color)
                                && right.iter().all(|p| *p == [0, 0, 0, 255])
                        })
            };
            if !renderer.with_readback(image, |_, parts| matches(&parts[0].1, w * 4))? {
                return Err("render readback mismatch".into());
            }
            if let Some(buffers) = copies {
                let valid = buffers[step - 2]
                    .map(0, 0, mode.width, mode.height, |map| {
                        matches(map.buffer(), map.stride() as usize)
                    })
                    .map_err(|e| format!("cannot verify GPU copy destination: {e}"))?;
                if !valid {
                    return Err("scanout copy mismatch".into());
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_keeping_the_largest_pixel_rate_local() {
        let mode = OutputMode::new;
        let screens = [
            (1, mode(1920, 1080, 60000)),
            (1, mode(1920, 1080, 60000)),
            (2, mode(3840, 2160, 120000)),
        ];
        assert!(transfer_cost(Some(2), &screens) < transfer_cost(Some(1), &screens));
        assert!(transfer_cost(Some(1), &screens) < transfer_cost(None, &screens));
    }
}
