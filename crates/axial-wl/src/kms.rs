use std::{
    collections::HashMap,
    error::Error,
    fs::File,
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    os::unix::fs::MetadataExt,
    path::Path,
    time::Duration,
};

use drm::{
    ClientCapability, Device as _, DriverCapability,
    buffer::{DrmFourcc, DrmModifier, PlanarBuffer},
    control::{
        AtomicCommitFlags as Flags, Device as _, Event, FbCmd2Flags, Mode, ModeFlags,
        ModeTypeFlags, PlaneType, ResourceHandle, ResourceHandles, atomic::AtomicModeReq,
        connector, crtc, framebuffer, plane, property,
    },
};
use gbm::BufferObjectFlags;
use smithay::{
    backend::{
        session::{Session as _, libseat::LibSeatSession},
        udev::UdevEvent,
    },
    reexports::rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl},
};

use crate::OutputMode;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub type ScanoutTarget = gbm::BufferObject<()>;

pub struct OutputInfo {
    pub name: String,
    pub device: libc::dev_t,
    pub mode: OutputMode,
    pub format: u32,
    pub modifiers: Vec<u64>,
    card: OwnedFd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanoutPath {
    Local,
    Prime(libc::dev_t),
    Copy,
}

impl std::fmt::Display for ScanoutPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Local => "local",
            Self::Prime(_) => "DRM PRIME",
            Self::Copy => "GPU copy",
        })
    }
}

pub struct ScanoutBuffers {
    pub targets: [ScanoutTarget; 2],
    allocator: Allocator,
}

struct Allocator {
    gbm: gbm::Device<OwnedFd>,
    path: ScanoutPath,
}

impl OutputInfo {
    pub fn allocate(&self, modifiers: &[u64], path: ScanoutPath) -> Result<ScanoutBuffers> {
        let fd = if let ScanoutPath::Prime(id) = path {
            let path = drm::node::DrmNode::from_dev_id(id)?
                .dev_path()
                .ok_or("missing DRM render node")?;
            let file = File::options()
                .read(true)
                .write(true)
                .open(&path)
                .map_err(|e| format!("opening {}: {e}", path.display()))?;
            if file.metadata()?.rdev() != id {
                return Err("DRM render node changed during selection".into());
            }
            file.into()
        } else {
            self.card.try_clone()?
        };
        let allocator = Allocator {
            gbm: gbm::Device::new(fd)?,
            path,
        };
        Ok(ScanoutBuffers {
            targets: allocator.allocate(self, modifiers)?,
            allocator,
        })
    }
}

impl Allocator {
    fn allocate(&self, info: &OutputInfo, modifiers: &[u64]) -> Result<[ScanoutTarget; 2]> {
        let format = DrmFourcc::try_from(info.format)?;
        if modifiers.is_empty() || !modifiers.iter().all(|m| info.modifiers.contains(m)) {
            return Err("expected Vulkan and KMS compatible modifiers".into());
        }
        let flags = match self.path {
            ScanoutPath::Local => BufferObjectFlags::RENDERING | BufferObjectFlags::SCANOUT,
            ScanoutPath::Prime(_) => BufferObjectFlags::RENDERING,
            ScanoutPath::Copy => BufferObjectFlags::SCANOUT,
        };
        let create = |choices: &[u64]| -> Result<ScanoutTarget> {
            let bo = self
                .gbm
                .create_buffer_object_with_modifiers2(
                    info.mode.width,
                    info.mode.height,
                    format,
                    choices.iter().copied().map(DrmModifier::from),
                    flags,
                )
                .map_err(|e| format!("GBM scanout allocation on {} failed: {e}", info.name))?;
            if bo.plane_count() != 1 || !choices.contains(&bo.modifier().into()) {
                return Err("GBM did not supply the negotiated single-plane layout".into());
            }
            Ok(bo)
        };
        let first = create(modifiers)?;
        let second = create(&[first.modifier().into()])?;
        Ok([first, second])
    }
}

// The layout is the renderer's. Only the GEM handle belongs to the display card.
struct Imported<'a>(&'a ScanoutTarget, drm::buffer::Handle);

impl PlanarBuffer for Imported<'_> {
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }
    fn format(&self) -> DrmFourcc {
        self.0.format()
    }
    fn modifier(&self) -> Option<DrmModifier> {
        Some(self.0.modifier())
    }
    fn pitches(&self) -> [u32; 4] {
        self.0.pitches()
    }
    fn offsets(&self) -> [u32; 4] {
        self.0.offsets()
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.1), None, None, None]
    }
}

pub(crate) struct Card<'a>(pub(crate) BorrowedFd<'a>);

impl AsFd for Card<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0
    }
}
impl drm::Device for Card<'_> {}
impl drm::control::Device for Card<'_> {}

// libseat must receive the same fd it opened, including on a partial initialization failure.
struct SeatDevice {
    session: LibSeatSession,
    fd: Option<OwnedFd>,
}

impl SeatDevice {
    fn card(&self) -> Card<'_> {
        Card(
            self.fd
                .as_ref()
                .expect("seat device retains its DRM file descriptor")
                .as_fd(),
        )
    }
}

impl Drop for SeatDevice {
    fn drop(&mut self) {
        if let Err(error) = self.session.close(
            self.fd
                .take()
                .expect("seat device closes its DRM file descriptor once"),
        ) {
            eprintln!("closing DRM device via libseat failed: {error}");
        }
    }
}

pub struct KmsDevice {
    // Drop GBM's duplicate of the DRM file before returning the original to libseat.
    configs: Vec<Config>,
    device: SeatDevice,
    id: libc::dev_t,
}

impl KmsDevice {
    pub fn open(
        session: &LibSeatSession,
        path: &Path,
        name: Option<&str>,
        hz: Option<u32>,
    ) -> Result<Self> {
        if !session.is_active() {
            return Err("libseat session is inactive".into());
        }
        let mut session = session.clone();
        let fd = session.open(path, OFlags::RDWR)?;
        let device = SeatDevice {
            session,
            fd: Some(fd),
        };
        let card = device.card();
        let id = smithay::reexports::rustix::fs::fstat(&card)?.st_rdev;
        let config = Config::find(&card, id, name, hz)?;
        // libseat ignores OFlags. A stale readiness event must never block dispatch.
        fcntl_setfl(&card, fcntl_getfl(&card)? | OFlags::NONBLOCK)?;
        Ok(Self {
            device,
            id,
            configs: vec![config],
        })
    }

    pub fn info(&self) -> &OutputInfo {
        &self.configs[0].info
    }

    fn other_connectors(&self) -> Result<Vec<String>> {
        let card = self.device.card();
        let mut names = Vec::new();
        for &id in card.resource_handles()?.connectors() {
            if self.configs.iter().any(|c| c.connector == id) {
                continue;
            }
            let port = card.get_connector(id, false)?;
            if port.state() == connector::State::Connected {
                names.push(port.to_string());
            }
        }
        Ok(names)
    }

    fn additional_config(&self, name: &str, hz: Option<u32>) -> Result<Config> {
        let card = self.device.card();
        let used_connectors = self.configs.iter().map(|c| c.connector).collect::<Vec<_>>();
        let used_crtcs = self.configs.iter().map(|c| c.crtc).collect::<Vec<_>>();
        let used_planes = self.configs.iter().map(|c| c.primary).collect::<Vec<_>>();
        Config::find_available(
            &card,
            self.id,
            Some(name),
            hz,
            &used_connectors,
            &used_crtcs,
            &used_planes,
        )
    }

    pub fn bind(self, buffers: ScanoutBuffers) -> Result<KmsOutput> {
        let ScanoutBuffers { targets, allocator } = buffers;
        let primary = BoundOutput::new(
            &self.device.card(),
            &self.configs[0],
            targets,
            allocator.path,
        )?;
        Ok(KmsOutput {
            kms: self,
            outputs: vec![primary],
            allocator,
        })
    }
}

/// Exercise GBM allocation and AddFB2 without changing the display.
/// The private DRM file owns every framebuffer and blob, including on early return.
pub fn probe_scanout(
    path: &Path,
    name: Option<&str>,
    hz: Option<u32>,
    allocate: impl FnOnce(&OutputInfo) -> Result<ScanoutBuffers>,
) -> Result<()> {
    let fd = File::options().read(true).write(true).open(path)?;
    let card = Card(fd.as_fd());
    let config = Config::find(&card, fd.metadata()?.rdev(), name, hz)?;
    let buffers = allocate(&config.info)?;
    config.prepare(&card, buffers.targets, buffers.allocator.path)?;
    Ok(())
}

#[derive(Default)]
struct Scanout {
    front: Option<usize>,
    queued: Option<usize>,
    restore_mode: bool,
}

impl Scanout {
    fn available(&self) -> Option<usize> {
        self.queued
            .is_none()
            .then(|| usize::from(self.front == Some(0)))
    }

    fn queue(
        &mut self,
        target: usize,
        commit: impl FnOnce(bool) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.available() != Some(target) {
            return Err(io::Error::other(
                "attempt to scan out an unavailable target",
            ));
        }
        commit(self.front.is_none() || self.restore_mode)?;
        self.restore_mode = false;
        self.queued = Some(target);
        Ok(())
    }

    fn complete(&mut self) -> Result<()> {
        self.front = Some(self.queued.take().ok_or("unexpected DRM page flip")?);
        Ok(())
    }
}

pub struct KmsOutput {
    // Destroy the GBM objects while the allocator's DRM file is still open.
    outputs: Vec<BoundOutput>,
    allocator: Allocator,
    kms: KmsDevice,
}

struct BoundOutput {
    pending_mode: Option<Mode>,
    connected: bool,
    retire_after_flip: bool,
    requests: Requests,
    scanout: Scanout,
}

impl BoundOutput {
    fn import<T>(
        card: &Card<'_>,
        config: &Config,
        allocator: &Allocator,
        modifiers: &[u64],
        import: impl FnOnce(&OutputInfo, &[ScanoutTarget; 2]) -> Result<T>,
    ) -> Result<(Self, T)> {
        let supported: Vec<_> = modifiers
            .iter()
            .copied()
            .filter(|m| config.info.modifiers.contains(m))
            .collect();
        let targets = allocator.allocate(&config.info, &supported)?;
        let output = Self::new(card, config, targets, allocator.path)?;
        let result = match import(&config.info, &output.requests.targets) {
            Ok(value) => value,
            Err(e) => {
                output.requests.release(card)?;
                return Err(e);
            }
        };
        Ok((output, result))
    }

    fn new(
        card: &Card<'_>,
        config: &Config,
        targets: [ScanoutTarget; 2],
        path: ScanoutPath,
    ) -> Result<Self> {
        let requests = config.prepare(card, targets, path)?;
        for fb in requests.framebuffers {
            if let Err(e) = card.atomic_commit(
                Flags::TEST_ONLY | Flags::ALLOW_MODESET,
                requests.flip(fb, true),
            ) {
                requests.release(card)?;
                return Err(
                    format!("atomic test commit for {} failed: {e}", config.info.name).into(),
                );
            }
        }
        Ok(Self {
            pending_mode: None,
            connected: true,
            retire_after_flip: false,
            requests,
            scanout: Scanout::default(),
        })
    }
}

impl KmsOutput {
    pub fn other_connectors(&self) -> Result<Vec<String>> {
        self.kms.other_connectors()
    }

    pub fn add_output<T>(
        &mut self,
        name: &str,
        hz: Option<u32>,
        modifiers: &[u64],
        import: impl FnOnce(&OutputInfo, &[ScanoutTarget; 2]) -> Result<T>,
    ) -> Result<T> {
        let config = self.kms.additional_config(name, hz)?;
        let card = self.kms.device.card();
        let (output, result) =
            BoundOutput::import(&card, &config, &self.allocator, modifiers, import)?;
        self.kms.configs.push(config);
        self.outputs.push(output);
        Ok(result)
    }

    pub fn is_active(&self) -> bool {
        self.kms.device.session.is_active()
    }

    pub fn switch_vt(&mut self, vt: i32) -> Result<()> {
        if self.outputs.iter().any(|o| o.scanout.queued.is_some()) {
            return Err("cannot switch VT with outstanding KMS flips".into());
        }
        self.disable(0..self.outputs.len())?;
        self.kms.device.session.change_vt(vt)?;
        Ok(())
    }

    pub fn resume(&mut self) -> Result<()> {
        // The previous master may have swapped CRTCs between connectors.
        // Detach the whole group before restoring outputs independently.
        // An external VT switch can leave flips outstanding. In that case
        // keep both buffers reserved until their page flip events arrive.
        if self.outputs.iter().all(|o| o.scanout.queued.is_none()) {
            self.disable(0..self.outputs.len())
                .map_err(|e| format!("resetting KMS outputs: {e}"))?;
        }
        for i in 0..self.outputs.len() {
            let output = &mut self.outputs[i];
            // Plane assignments (in particular the cursor) belong to the last
            // DRM master. Rebuild the modeset from the current assignments.
            let r = &mut output.requests;
            (r.enable, r.fb_id) =
                self.kms.configs[i].modeset(&self.kms.device.card(), r.mode_blob)?;
            output.scanout.restore_mode = true;
            if output.scanout.queued.is_none() && std::mem::take(&mut output.retire_after_flip) {
                self.disable_idle(i)?;
            }
            self.refresh_connector(i)?;
        }
        Ok(())
    }

    pub fn event_fd(&self) -> io::Result<OwnedFd> {
        self.kms.device.card().as_fd().try_clone_to_owned()
    }

    pub fn check_device(&mut self, event: UdevEvent) -> Result<()> {
        match event {
            UdevEvent::Removed { device_id } if device_id == self.kms.id => {
                Err("DRM device removed".into())
            }
            UdevEvent::Changed { device_id } if device_id == self.kms.id => {
                for i in 0..self.outputs.len() {
                    self.refresh_connector(i)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    // Called only after the renderer has retired its submission. A pending
    // display flip must also retire before either old buffer can be replaced.
    pub fn reconfigure<T>(
        &mut self,
        index: usize,
        modifiers: &[u64],
        import: impl FnOnce(&OutputInfo, &[ScanoutTarget; 2]) -> Result<T>,
    ) -> Result<Option<T>> {
        let output = &mut self.outputs[index];
        if output.scanout.queued.is_some() {
            return Ok(None);
        }
        let Some(mode) = output.pending_mode.take() else {
            return Ok(None);
        };
        let config = &mut self.kms.configs[index];
        let card = self.kms.device.card();
        let (width, height) = mode.size();
        let previous = (config.mode, config.info.mode);
        config.mode = mode;
        config.info.mode = OutputMode {
            width: width.into(),
            height: height.into(),
            refresh_millihz: refresh_mhz(&mode),
        };
        match BoundOutput::import(&card, config, &self.allocator, modifiers, import) {
            Ok((next, value)) => {
                let old = std::mem::replace(output, next);
                if let Err(e) = old.requests.release(&card) {
                    eprintln!("axial: releasing retired scanout: {e}");
                }
                Ok(Some(value))
            }
            Err(e) => {
                (config.mode, config.info.mode) = previous;
                Err(e)
            }
        }
    }

    pub fn connected(&self, index: usize) -> bool {
        self.outputs[index].connected
    }

    pub fn refresh_connector(&mut self, index: usize) -> Result<()> {
        let config = &self.kms.configs[index];
        let info = self
            .kms
            .device
            .card()
            .get_connector(config.connector, true)?;
        let selected = if info.state() == connector::State::Connected {
            Config::select_mode(&info, config.hz)
                .map_err(|e| eprintln!("axial: {e}"))
                .ok()
        } else {
            None
        };
        let connected = selected == Some(config.mode);
        let output = &mut self.outputs[index];
        output.pending_mode = selected.filter(|m| *m != config.mode);
        if output.connected != connected {
            output.connected = connected;
            eprintln!(
                "axial: {} connected with configured mode: {connected}",
                config.info.name
            );
            if output.scanout.queued.is_some() {
                output.retire_after_flip = true;
            } else {
                self.disable_idle(index)?;
            }
        }
        Ok(())
    }

    // A pending flip still owns both buffers. Retire it through its event first.
    fn disable_idle(&mut self, index: usize) -> Result<()> {
        if self.outputs[index].scanout.front.is_some() {
            self.disable(index..index + 1)?;
        }
        Ok(())
    }

    fn disable(&mut self, indices: std::ops::Range<usize>) -> Result<()> {
        let card = self.kms.device.card();
        let configs = &self.kms.configs[indices.clone()];
        let mut request = AtomicModeReq::new();
        let managed = |crtc| configs.iter().any(|c| c.crtc == crtc);
        for &connector in card.resource_handles()?.connectors() {
            if let Some(encoder) = card.get_connector(connector, false)?.current_encoder()
                && let Some(crtc) = card.get_encoder(encoder)?.crtc()
                && managed(crtc)
            {
                properties(&card, connector, &mut request, &[("CRTC_ID", 0)])?;
            }
        }
        for config in configs {
            properties(
                &card,
                config.crtc,
                &mut request,
                &[("ACTIVE", 0), ("MODE_ID", 0)],
            )?;
        }
        for plane in card.plane_handles()? {
            if let Some(crtc) = card.get_plane(plane)?.crtc()
                && managed(crtc)
            {
                properties(&card, plane, &mut request, &[("FB_ID", 0), ("CRTC_ID", 0)])?;
            }
        }
        // Blocking modeset: release fronts only after the whole commit succeeds.
        card.atomic_commit(Flags::ALLOW_MODESET, request)?;
        for output in &mut self.outputs[indices] {
            output.scanout.front = None;
        }
        Ok(())
    }

    pub fn available_target(&self, output: usize) -> Option<usize> {
        self.outputs.get(output)?.scanout.available()
    }

    pub fn front_target(&self, output: usize) -> Option<usize> {
        self.outputs[output].scanout.front
    }

    pub fn present(&mut self, index: usize, target: usize) -> io::Result<()> {
        if !self.is_active() {
            return Err(io::Error::other(
                "lost libseat session before atomic commit",
            ));
        }
        let card = self.kms.device.card();
        let output = self
            .outputs
            .get_mut(index)
            .ok_or_else(|| io::Error::other("unknown output"))?;
        let framebuffer = *output
            .requests
            .framebuffers
            .get(target)
            .ok_or_else(|| io::Error::other("unknown scanout target"))?;
        output.scanout.queue(target, |first| {
            let mut flags = Flags::PAGE_FLIP_EVENT | Flags::NONBLOCK;
            if first {
                flags |= Flags::ALLOW_MODESET;
            }
            let request = output.requests.flip(framebuffer, first);
            card.atomic_commit(flags, request)
        })
    }

    pub fn receive_page_flips(&mut self) -> Result<Vec<(usize, Duration, u32)>> {
        let events = match self.kms.device.card().receive_events() {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Vec::new()),
            result => result?,
        };
        let active = self.is_active();
        let mut flips = Vec::new();
        for event in events {
            if let Event::PageFlip(event) = event {
                let Some((index, output)) = self
                    .kms
                    .configs
                    .iter()
                    .zip(&mut self.outputs)
                    .enumerate()
                    .find(|(_, (config, _))| config.crtc == event.crtc)
                else {
                    return Err("page flip on an unexpected CRTC".into());
                };
                output.1.scanout.complete()?;
                if active && std::mem::take(&mut output.1.retire_after_flip) {
                    self.disable_idle(index)?;
                }
                flips.push((index, event.duration, event.frame));
            }
        }
        Ok(flips)
    }

    pub fn shutdown(mut self) -> Result<()> {
        // Never issue modesets after revoke or guess that an outstanding flip finished.
        // In those cases close the DRM file and let the kernel retire its references.
        if !self.kms.device.session.is_active()
            || self.outputs.iter().any(|o| o.scanout.queued.is_some())
        {
            return Ok(());
        }
        if self.outputs.iter().any(|o| o.scanout.front.is_some()) {
            self.disable(0..self.outputs.len())?;
        }
        let card = self.kms.device.card();
        for output in self.outputs {
            output.requests.release(&card)?;
        }
        Ok(())
    }
}

struct Requests {
    targets: [ScanoutTarget; 2],
    enable: AtomicModeReq,
    primary: plane::Handle,
    fb_id: property::Handle,
    framebuffers: [framebuffer::Handle; 2],
    mode_blob: u64,
}

impl Requests {
    fn release(&self, card: &Card<'_>) -> Result<()> {
        for fb in self.framebuffers {
            card.destroy_framebuffer(fb)?;
        }
        card.destroy_property_blob(self.mode_blob)?;
        Ok(())
    }

    fn flip(&self, framebuffer: framebuffer::Handle, first: bool) -> AtomicModeReq {
        let mut request = if first {
            self.enable.clone()
        } else {
            AtomicModeReq::new()
        };
        request.add_property(
            self.primary,
            self.fb_id,
            property::Value::Framebuffer(Some(framebuffer)),
        );
        request
    }
}

struct Config {
    hz: Option<u32>,
    info: OutputInfo,
    connector: connector::Handle,
    crtc: crtc::Handle,
    primary: plane::Handle,
    mode: Mode,
}

impl Config {
    fn find(card: &Card<'_>, id: libc::dev_t, name: Option<&str>, hz: Option<u32>) -> Result<Self> {
        Self::find_available(card, id, name, hz, &[], &[], &[])
    }

    fn find_available(
        card: &Card<'_>,
        id: libc::dev_t,
        name: Option<&str>,
        hz: Option<u32>,
        used_connectors: &[connector::Handle],
        used_crtcs: &[crtc::Handle],
        used_planes: &[plane::Handle],
    ) -> Result<Self> {
        card.set_client_capability(ClientCapability::UniversalPlanes, true)?;
        card.set_client_capability(ClientCapability::Atomic, true)?;
        for cap in [
            DriverCapability::AddFB2Modifiers,
            DriverCapability::CRTCInVBlankEvent,
            DriverCapability::MonotonicTimestamp,
        ] {
            if card.get_driver_capability(cap)? == 0 {
                return Err(format!("missing DRM capability {cap:?}").into());
            }
        }
        let resources = card.resource_handles()?;
        let mut errors = Vec::new();
        for &connector in resources.connectors() {
            if used_connectors.contains(&connector) {
                continue;
            }
            let port = card.get_connector(connector, false)?;
            if port.state() != connector::State::Connected
                || name.is_some_and(|n| n != port.to_string())
            {
                continue;
            }
            match Self::for_port(card, id, hz, &resources, &port, used_crtcs, used_planes) {
                Ok(config) => return Ok(config),
                Err(error) => errors.push(format!("{port}: {error}")),
            }
        }
        if errors.is_empty() {
            return Err(format!(
                "no connected output matching {}",
                name.unwrap_or("any connector")
            )
            .into());
        }
        Err(errors.join(", ").into())
    }

    fn select_mode(port: &connector::Info, hz: Option<u32>) -> Result<Mode> {
        let preferred = port
            .modes()
            .iter()
            .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or_else(|| port.modes().first())
            .ok_or_else(|| format!("{port} has no modes"))?;
        let mode = match hz {
            None => *port
                .modes()
                .iter()
                .max_by_key(|m| {
                    let (w, h) = m.size();
                    (
                        u32::from(w) * u32::from(h),
                        refresh_mhz(m),
                        m.mode_type().contains(ModeTypeFlags::PREFERRED),
                    )
                })
                .expect("connector has at least one mode"),
            Some(hz) => *port
                .modes()
                .iter()
                .filter(|m| {
                    m.size() == preferred.size()
                        && refresh_mhz(m).abs_diff(hz.saturating_mul(1000)) < 500
                })
                .min_by_key(|m| refresh_mhz(m).abs_diff(hz.saturating_mul(1000)))
                .ok_or_else(|| {
                    format!("{port} does not support {:?} at {hz} Hz", preferred.size())
                })?,
        };
        Ok(mode)
    }

    fn for_port(
        card: &Card<'_>,
        id: libc::dev_t,
        hz: Option<u32>,
        resources: &ResourceHandles,
        port: &connector::Info,
        used_crtcs: &[crtc::Handle],
        used_planes: &[plane::Handle],
    ) -> Result<Self> {
        let mode = Self::select_mode(port, hz)?;
        let crtc = find_crtc(card, resources, port, used_crtcs)?;
        let (primary, format, modifiers) = find_primary(card, resources, crtc, used_planes)?;
        let (width, height) = mode.size();
        let info = OutputInfo {
            name: port.to_string(),
            device: id,
            mode: OutputMode {
                width: width.into(),
                height: height.into(),
                refresh_millihz: refresh_mhz(&mode),
            },
            format: format as u32,
            modifiers,
            card: card.as_fd().try_clone_to_owned()?,
        };
        Ok(Self {
            info,
            hz,
            connector: port.handle(),
            crtc,
            primary,
            mode,
        })
    }

    fn prepare(
        &self,
        card: &Card<'_>,
        targets: [ScanoutTarget; 2],
        path: ScanoutPath,
    ) -> Result<Requests> {
        let register = |bo: &ScanoutTarget| -> Result<framebuffer::Handle> {
            let fb = if matches!(path, ScanoutPath::Prime(_)) {
                let handle = card
                    .prime_fd_to_buffer(bo.fd()?.as_fd())
                    .map_err(|e| format!("DRM PRIME import on {} failed: {e}", self.info.name))?;
                let result =
                    card.add_planar_framebuffer(&Imported(bo, handle), FbCmd2Flags::MODIFIERS);
                // AddFB2 retains the imported buffer on success.
                card.close_buffer(handle)?;
                result?
            } else {
                card.add_planar_framebuffer(bo, FbCmd2Flags::MODIFIERS)?
            };
            let actual = card.get_planar_framebuffer(fb)?;
            // GETFB2 creates fresh GEM handles when the caller is DRM master.
            for handle in actual.buffers().into_iter().flatten() {
                card.close_buffer(handle)?;
            }
            if actual.size() != bo.size()
                || actual.pixel_format() != bo.format()
                || actual.modifier() != Some(bo.modifier())
                || actual.pitches() != bo.pitches()
                || actual.offsets() != bo.offsets()
            {
                return Err(format!("DRM framebuffer differs from GBM layout: {actual:?}").into());
            }
            Ok(fb)
        };
        let framebuffers = [register(&targets[0])?, register(&targets[1])?];
        let mode_blob = card
            .create_property_blob(&self.mode)?
            .as_blob()
            .ok_or("missing DRM mode blob")?;
        let (enable, fb_id) = self.modeset(card, mode_blob)?;
        Ok(Requests {
            targets,
            enable,
            framebuffers,
            primary: self.primary,
            fb_id,
            mode_blob,
        })
    }

    fn modeset(
        &self,
        card: &Card<'_>,
        mode_blob: u64,
    ) -> Result<(AtomicModeReq, property::Handle)> {
        let mut enable = AtomicModeReq::new();
        let crtc = u64::from(u32::from(self.crtc));
        let width = u64::from(self.info.mode.width);
        let height = u64::from(self.info.mode.height);
        properties(card, self.connector, &mut enable, &[("CRTC_ID", crtc)])?;
        properties(
            card,
            self.crtc,
            &mut enable,
            &[("ACTIVE", 1), ("MODE_ID", mode_blob)],
        )?;
        let plane_props = properties(
            card,
            self.primary,
            &mut enable,
            &[
                ("CRTC_ID", crtc),
                ("SRC_X", 0),
                ("SRC_Y", 0),
                ("SRC_W", width << 16),
                ("SRC_H", height << 16),
                ("CRTC_X", 0),
                ("CRTC_Y", 0),
                ("CRTC_W", width),
                ("CRTC_H", height),
            ],
        )?;
        let fb_id = plane_props.get("FB_ID").ok_or("missing FB_ID")?.handle();
        // Remove any stale cursor or overlay left on this CRTC by the previous master.
        for handle in card.plane_handles()? {
            if handle != self.primary && card.get_plane(handle)?.crtc() == Some(self.crtc) {
                properties(card, handle, &mut enable, &[("FB_ID", 0), ("CRTC_ID", 0)])?;
            }
        }
        Ok((enable, fb_id))
    }
}

fn properties<H: ResourceHandle>(
    card: &Card<'_>,
    object: H,
    request: &mut AtomicModeReq,
    values: &[(&str, u64)],
) -> Result<HashMap<String, property::Info>> {
    let props = card.get_properties(object)?.as_hashmap(card)?;
    for &(name, value) in values {
        let handle = props
            .get(name)
            .ok_or_else(|| format!("missing DRM property {name}"))?
            .handle();
        request.add_raw_property(object.into(), handle, value);
    }
    Ok(props)
}

fn find_crtc(
    card: &Card<'_>,
    resources: &ResourceHandles,
    port: &connector::Info,
    used: &[crtc::Handle],
) -> Result<crtc::Handle> {
    // Keep the existing binding when present. Never steal another connector's CRTC.
    if let Some(encoder) = port.current_encoder()
        && let Some(crtc) = card.get_encoder(encoder)?.crtc()
        && !used.contains(&crtc)
    {
        return Ok(crtc);
    }
    for &encoder in port.encoders() {
        let encoder = card.get_encoder(encoder)?;
        for crtc in resources.filter_crtcs(encoder.possible_crtcs()) {
            if !used.contains(&crtc) && card.get_crtc(crtc)?.mode().is_none() {
                return Ok(crtc);
            }
        }
    }
    Err(format!("no available CRTC for {port}").into())
}

fn find_primary(
    card: &Card<'_>,
    resources: &ResourceHandles,
    crtc: crtc::Handle,
    used: &[plane::Handle],
) -> Result<(plane::Handle, DrmFourcc, Vec<u64>)> {
    for handle in card.plane_handles()? {
        let plane = card.get_plane(handle)?;
        if used.contains(&handle)
            || plane.crtc().is_some_and(|c| c != crtc)
            || !resources
                .filter_crtcs(plane.possible_crtcs())
                .contains(&crtc)
        {
            continue;
        }
        let mut primary = false;
        let mut formats = None;
        for (&property, &value) in card.get_properties(handle)?.iter() {
            match card.get_property(property)?.name().to_bytes() {
                b"type" => primary = value == PlaneType::Primary as u64,
                b"IN_FORMATS" => formats = Some(value),
                _ => {}
            }
        }
        if primary {
            let blob = card.get_property_blob(formats.ok_or("primary plane lacks IN_FORMATS")?)?;
            for format in [DrmFourcc::Xrgb8888, DrmFourcc::Argb8888] {
                let modifiers = modifiers(&blob, format as u32)?;
                if !modifiers.is_empty() {
                    return Ok((handle, format, modifiers));
                }
            }
        }
    }
    Err("no primary plane for XR24 or AR24 with explicit modifiers".into())
}

// drm_format_modifier_blob entries use a 64-bit bitmap over a sliding window
// of the format table. The modifier itself is opaque.
fn modifiers(blob: &[u8], format: u32) -> Result<Vec<u64>> {
    let word = |i| -> Result<u32> {
        Ok(u32::from_ne_bytes(
            blob.get(i..i + 4)
                .ok_or("short IN_FORMATS header")?
                .try_into()?,
        ))
    };
    if word(0)? != 1 || word(4)? != 0 {
        return Err("unsupported IN_FORMATS version or flags".into());
    }
    let table = |start: u32, count: u32, size: usize| -> Result<&[u8]> {
        let len = (count as usize)
            .checked_mul(size)
            .ok_or("invalid IN_FORMATS count")?;
        blob.get(start as usize..)
            .and_then(|b| b.get(..len))
            .ok_or_else(|| "truncated IN_FORMATS table".into())
    };
    let formats = table(word(12)?, word(8)?, 4)?;
    let entries = table(word(20)?, word(16)?, 24)?;
    let mut out = Vec::new();
    if let Some(index) = formats
        .as_chunks::<4>()
        .0
        .iter()
        .position(|v| *v == format.to_ne_bytes())
    {
        for entry in entries.as_chunks::<24>().0 {
            let mask = u64::from_ne_bytes(entry[..8].try_into()?);
            let offset = u32::from_ne_bytes(entry[8..12].try_into()?) as usize;
            if let Some(bit) = index.checked_sub(offset).filter(|&i| i < 64)
                && mask & (1 << bit) != 0
            {
                let modifier = u64::from_ne_bytes(entry[16..24].try_into()?);
                if modifier != u64::from(DrmModifier::Invalid) {
                    out.push(modifier);
                }
            }
        }
    }
    Ok(out)
}

fn refresh_mhz(mode: &Mode) -> u32 {
    let mut numerator = u64::from(mode.clock()) * 1_000_000;
    let mut denominator =
        u64::from(mode.hsync().2) * u64::from(mode.vsync().2) * u64::from(mode.vscan().max(1));
    if mode.flags().contains(ModeFlags::INTERLACE) {
        numerator *= 2;
    }
    if mode.flags().contains(ModeFlags::DBLSCAN) {
        denominator *= 2;
    }
    ((numerator + denominator / 2) / denominator) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_commits_and_queued_flips_do_not_release_the_front() {
        let mut state = Scanout::default();
        let busy = |_| Err(io::Error::from_raw_os_error(libc::EBUSY));
        assert!(state.queue(0, busy).is_err());
        state
            .queue(0, |first| {
                assert!(first);
                Ok(())
            })
            .expect("available scanout buffer can be queued");
        assert_eq!(state.available(), None);
        state
            .complete()
            .expect("queued scanout completion succeeds");
        assert!(state.queue(1, busy).is_err());
        assert_eq!(state.available(), Some(1));
        assert!(
            state
                .queue(0, |_| panic!("front was submitted twice"))
                .is_err()
        );
        state
            .queue(1, |first| {
                assert!(!first);
                Ok(())
            })
            .expect("available scanout buffer can be queued");
        assert_eq!(state.available(), None);
        assert!(
            state
                .queue(1, |_| panic!("queued target was reused"))
                .is_err()
        );
        state
            .complete()
            .expect("queued scanout completion succeeds");
        assert!(state.complete().is_err());
        assert_eq!(state.available(), Some(0));
    }

    #[test]
    fn resume_preserves_pending_flip_and_requires_modeset_until_commit_succeeds() {
        let mut state = Scanout::default();
        state
            .queue(0, |_| Ok(()))
            .expect("scanout request is accepted");
        state.restore_mode = true;
        assert_eq!(state.available(), None);
        state
            .complete()
            .expect("queued scanout completion succeeds");
        assert_eq!(state.available(), Some(1));
        assert!(
            state
                .queue(1, |_| Err(io::ErrorKind::WouldBlock.into()))
                .is_err()
        );
        state
            .queue(1, |modeset| {
                assert!(modeset);
                Ok(())
            })
            .expect("available scanout buffer can be queued");
    }

    #[test]
    fn modifier_bitmap_is_relative_to_its_format_offset() {
        let mut blob = [0u8; 312];
        for (index, value) in [1u32, 0, 65, 24, 1, 288].into_iter().enumerate() {
            blob[4 * index..4 * index + 4].copy_from_slice(&value.to_ne_bytes());
        }
        let xr = DrmFourcc::Xrgb8888 as u32;
        blob[280..284].copy_from_slice(&xr.to_ne_bytes());
        blob[288..296].copy_from_slice(&1u64.to_ne_bytes());
        blob[296..300].copy_from_slice(&64u32.to_ne_bytes());
        blob[304..].copy_from_slice(&0x0300_0000_0060_6014u64.to_ne_bytes());
        assert_eq!(
            modifiers(&blob, xr).expect("modifier blob is valid"),
            [0x0300_0000_0060_6014]
        );
        assert!(
            modifiers(&blob, DrmFourcc::Argb8888 as u32)
                .expect("modifier blob is valid")
                .is_empty()
        );
        assert!(modifiers(&blob[..311], xr).is_err());
    }
}
