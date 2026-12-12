use std::{
    error::Error,
    fs,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

use drm::{
    ClientCapability, Device as DrmDevice,
    buffer::{DrmFourcc, DrmModifier, PlanarBuffer},
    control::{
        AtomicCommitFlags, Device as DrmControlDevice, FbCmd2Flags, Mode, ModeTypeFlags,
        ResourceHandle, atomic::AtomicModeReq, connector, crtc, framebuffer, plane,
    },
};

use crate::{OutputMode, Session};

const ARGB8888: u32 = u32::from_le_bytes(*b"AR24");

pub struct ScanoutTarget {
    pub fd: OwnedFd,
    pub size: [u32; 2],
    pub format: u32,
    pub modifier: u64,
    pub pitch: u32,
    pub offset: u32,
}

#[derive(Clone)]
pub struct OutputCandidate {
    path: PathBuf,
    size: [u32; 2],
    drm_device: (i64, i64),
}

impl OutputCandidate {
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn drm_device(&self) -> (i64, i64) {
        self.drm_device
    }
}

pub fn discover_outputs() -> Result<Vec<OutputCandidate>, Box<dyn Error>> {
    let mut outputs = Vec::new();
    for entry in fs::read_dir("/dev/dri")? {
        let path = entry?.path();
        if !is_card(&path) {
            continue;
        }
        let Some(size) = preferred_extent(&path)? else {
            continue;
        };
        let device_id = fs::metadata(&path)?.rdev();
        outputs.push(OutputCandidate {
            path,
            size,
            drm_device: (libc::major(device_id) as i64, libc::minor(device_id) as i64),
        });
    }
    Ok(outputs)
}

struct ImportedTarget {
    handle: drm::buffer::Handle,
    framebuffer: framebuffer::Handle,
}

struct Card<'a>(BorrowedFd<'a>);

impl AsFd for Card<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0
    }
}

impl DrmDevice for Card<'_> {}
impl DrmControlDevice for Card<'_> {}

struct Buffer {
    size: (u32, u32),
    handle: drm::buffer::Handle,
    modifier: DrmModifier,
    pitch: u32,
    offset: u32,
}

impl PlanarBuffer for Buffer {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn format(&self) -> DrmFourcc {
        DrmFourcc::Argb8888
    }

    fn modifier(&self) -> Option<DrmModifier> {
        Some(self.modifier)
    }

    fn pitches(&self) -> [u32; 4] {
        [self.pitch, 0, 0, 0]
    }

    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.handle), None, None, None]
    }

    fn offsets(&self) -> [u32; 4] {
        [self.offset, 0, 0, 0]
    }
}

pub struct KmsOutput {
    session: Option<Session>,
    device_fd: Option<OwnedFd>,
    event_fd: Option<OwnedFd>,
    targets: Vec<ImportedTarget>,
    mode_blob: Option<u64>,
    connector: Option<connector::Handle>,
    crtc: Option<crtc::Handle>,
    primary: Option<plane::Handle>,
    size: [u32; 2],
    front: Option<usize>,
    queued: Option<usize>,
    closed: bool,
}

impl KmsOutput {
    pub fn new(
        mut session: Session,
        candidate: OutputCandidate,
        targets: [ScanoutTarget; 2],
    ) -> Result<(Self, OutputMode), Box<dyn Error>> {
        let size = candidate.size;
        if size.contains(&0) || targets.iter().any(|target| target.size != size) {
            return Err("KMS targets must match a nonzero output extent".into());
        }
        if targets.iter().any(|target| target.format != ARGB8888) {
            return Err("KMS currently requires ARGB8888 scanout targets".into());
        }
        let device_fd = session.open_device(&candidate.path)?;
        let event_fd = device_fd.as_fd().try_clone_to_owned()?;
        let mut output = Self {
            session: Some(session),
            device_fd: Some(device_fd),
            event_fd: Some(event_fd),
            targets: Vec::with_capacity(2),
            mode_blob: None,
            connector: None,
            crtc: None,
            primary: None,
            size,
            front: None,
            queued: None,
            closed: false,
        };
        let mode = output.initialize(targets)?;
        Ok((output, mode))
    }

    fn initialize(&mut self, targets: [ScanoutTarget; 2]) -> Result<OutputMode, Box<dyn Error>> {
        let fd = self.device_fd.as_ref().ok_or("DRM device is closed")?;
        let card = Card(fd.as_fd());
        card.set_client_capability(ClientCapability::UniversalPlanes, true)?;
        card.set_client_capability(ClientCapability::Atomic, true)?;
        let resources = card.resource_handles()?;
        let (connector, crtc, mode) = find_output(&card, &resources, self.size)?;
        let primary = find_primary(&card, &resources, crtc)?;
        self.connector = Some(connector);
        self.crtc = Some(crtc);
        self.primary = Some(primary);

        for target in targets {
            let handle = card.prime_fd_to_buffer(target.fd.as_fd())?;
            let buffer = Buffer {
                size: (target.size[0], target.size[1]),
                handle,
                modifier: DrmModifier::from(target.modifier),
                pitch: target.pitch,
                offset: target.offset,
            };
            let framebuffer = match card.add_planar_framebuffer(&buffer, FbCmd2Flags::MODIFIERS) {
                Ok(framebuffer) => framebuffer,
                Err(error) => {
                    card.close_buffer(handle)?;
                    return Err(error.into());
                }
            };
            self.targets.push(ImportedTarget {
                handle,
                framebuffer,
            });
        }

        let blob = card.create_property_blob(&mode)?;
        let id = blob.as_blob().ok_or("DRM mode blob has no ID")?;
        self.mode_blob = Some(id);
        self.commit(
            0,
            AtomicCommitFlags::TEST_ONLY | AtomicCommitFlags::ALLOW_MODESET,
        )?;
        Ok(OutputMode {
            width: self.size[0],
            height: self.size[1],
            refresh_millihz: mode
                .vrefresh()
                .checked_mul(1000)
                .ok_or("DRM refresh rate overflows millihertz")?,
        })
    }

    pub fn take_event_fd(&mut self) -> Result<OwnedFd, Box<dyn Error>> {
        self.event_fd
            .take()
            .ok_or_else(|| "DRM event fd was already taken".into())
    }

    pub fn available_target(&self) -> Option<usize> {
        if self.queued.is_some() {
            return None;
        }
        (0..2).find(|target| Some(*target) != self.front)
    }

    pub fn present(&mut self, target: usize) -> Result<(), Box<dyn Error>> {
        if target >= self.targets.len() || self.available_target() != Some(target) {
            return Err("KMS target is not available for presentation".into());
        }
        let first_modeset = self.front.is_none();
        let flags = if first_modeset {
            AtomicCommitFlags::ALLOW_MODESET | AtomicCommitFlags::PAGE_FLIP_EVENT
        } else {
            AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT
        };
        self.commit(target, flags)?;
        self.queued = Some(target);
        Ok(())
    }

    pub fn receive_page_flip(&mut self) -> Result<Option<(usize, Duration)>, Box<dyn Error>> {
        let fd = self.device_fd.as_ref().ok_or("DRM device is closed")?;
        let card = Card(fd.as_fd());
        let mut timestamp = None;
        for event in card.receive_events()? {
            if let drm::control::Event::PageFlip(event) = event {
                if Some(event.crtc) != self.crtc {
                    continue;
                }
                let target = self
                    .queued
                    .take()
                    .ok_or("received a page flip without a queued target")?;
                self.front = Some(target);
                timestamp = Some((target, event.duration));
            }
        }
        Ok(timestamp)
    }

    pub fn shutdown(mut self) -> Result<(), Box<dyn Error>> {
        self.close()
    }

    fn commit(&self, target: usize, flags: AtomicCommitFlags) -> Result<(), Box<dyn Error>> {
        let fd = self.device_fd.as_ref().ok_or("DRM device is closed")?;
        let card = Card(fd.as_fd());
        let mut request = AtomicModeReq::new();
        let connector = self.connector.ok_or("DRM connector is not initialized")?;
        let crtc = self.crtc.ok_or("DRM CRTC is not initialized")?;
        let primary = self.primary.ok_or("DRM primary plane is not initialized")?;
        add_properties(
            &card,
            &mut request,
            connector,
            &[("CRTC_ID", u64::from(u32::from(crtc)))],
        )?;
        if flags.contains(AtomicCommitFlags::ALLOW_MODESET) {
            add_properties(
                &card,
                &mut request,
                crtc,
                &[
                    (
                        "MODE_ID",
                        u64::from(self.mode_blob.ok_or("DRM mode is not initialized")?),
                    ),
                    ("ACTIVE", 1),
                ],
            )?;
        }
        add_properties(
            &card,
            &mut request,
            primary,
            &[
                (
                    "FB_ID",
                    u64::from(u32::from(self.targets[target].framebuffer)),
                ),
                ("CRTC_ID", u64::from(u32::from(crtc))),
                ("SRC_X", 0),
                ("SRC_Y", 0),
                ("SRC_W", u64::from(self.size[0]) << 16),
                ("SRC_H", u64::from(self.size[1]) << 16),
                ("CRTC_X", 0),
                ("CRTC_Y", 0),
                ("CRTC_W", u64::from(self.size[0])),
                ("CRTC_H", u64::from(self.size[1])),
            ],
        )?;
        card.atomic_commit(flags, request)
            .map_err(|error| std::io::Error::other(format!("atomic KMS commit: {error}")))?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), Box<dyn Error>> {
        if self.closed {
            return Ok(());
        }
        self.event_fd.take();
        let mut errors = Vec::new();
        let mut safe_to_destroy = self.session.as_ref().is_some_and(Session::is_active);
        if !safe_to_destroy {
            self.targets.clear();
            self.mode_blob.take();
            self.device_fd.take();
            self.session.take();
            self.closed = true;
            return Ok(());
        }
        while self.queued.is_some() {
            match self.receive_page_flip() {
                Ok(Some(_)) => {}
                Ok(None) => continue,
                Err(error) => {
                    errors.push(format!("waiting for page flip: {error}"));
                    safe_to_destroy = false;
                    break;
                }
            }
        }
        if safe_to_destroy && self.front.is_some() {
            if let Err(error) = self.disable() {
                errors.push(format!("disabling scanout: {error}"));
                safe_to_destroy = false;
            }
        }
        if let Some(fd) = self.device_fd.as_ref() {
            let card = Card(fd.as_fd());
            if safe_to_destroy {
                for target in self.targets.drain(..) {
                    if let Err(error) = card.destroy_framebuffer(target.framebuffer) {
                        errors.push(format!("destroying framebuffer: {error}"));
                    }
                    if let Err(error) = card.close_buffer(target.handle) {
                        errors.push(format!("closing GEM buffer: {error}"));
                    }
                }
            } else {
                self.targets.clear();
            }
            if let Some(blob) = self.mode_blob.take() {
                if let Err(error) = card.destroy_property_blob(blob) {
                    errors.push(format!("destroying mode blob: {error}"));
                }
            }
        }
        if let (Some(session), Some(fd)) = (self.session.as_mut(), self.device_fd.take()) {
            if let Err(error) = session.close_device(fd) {
                errors.push(format!("closing session device: {error}"));
            }
        }
        self.session.take();
        self.front = None;
        self.queued = None;
        self.closed = true;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(std::io::Error::other(errors.join("; ")).into())
        }
    }

    fn disable(&self) -> Result<(), Box<dyn Error>> {
        let fd = self.device_fd.as_ref().ok_or("DRM device is closed")?;
        let card = Card(fd.as_fd());
        let mut request = AtomicModeReq::new();
        add_properties(
            &card,
            &mut request,
            self.connector.ok_or("DRM connector is not initialized")?,
            &[("CRTC_ID", 0)],
        )?;
        add_properties(
            &card,
            &mut request,
            self.crtc.ok_or("DRM CRTC is not initialized")?,
            &[("ACTIVE", 0)],
        )?;
        add_properties(
            &card,
            &mut request,
            self.primary.ok_or("DRM primary plane is not initialized")?,
            &[("FB_ID", 0), ("CRTC_ID", 0)],
        )?;
        card.atomic_commit(AtomicCommitFlags::ALLOW_MODESET, request)?;
        Ok(())
    }
}

impl Drop for KmsOutput {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn find_output(
    card: &Card<'_>,
    resources: &drm::control::ResourceHandles,
    size: [u32; 2],
) -> Result<(connector::Handle, crtc::Handle, Mode), Box<dyn Error>> {
    let size = (size[0].try_into()?, size[1].try_into()?);
    let mut fallback = None;
    for connector in resources.connectors() {
        let info = card.get_connector(*connector, false)?;
        if info.state() != connector::State::Connected {
            continue;
        }
        let Some(mode) = info
            .modes()
            .iter()
            .filter(|mode| mode.size() == size)
            .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or_else(|| info.modes().iter().find(|mode| mode.size() == size))
            .copied()
        else {
            continue;
        };
        for encoder in info.encoders() {
            let encoder = card.get_encoder(*encoder)?;
            if let Some(crtc) = resources
                .filter_crtcs(encoder.possible_crtcs())
                .into_iter()
                .next()
            {
                let result = (*connector, crtc, mode);
                if mode.mode_type().contains(ModeTypeFlags::PREFERRED) {
                    return Ok(result);
                }
                fallback = Some(result);
                break;
            }
        }
    }
    fallback.ok_or_else(|| "no connected output supports the render-target extent".into())
}

fn is_card(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("card"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

fn preferred_extent(card: &Path) -> Result<Option<[u32; 2]>, Box<dyn Error>> {
    let card_name = card
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid DRM card path")?;
    let prefix = format!("{card_name}-");
    for entry in fs::read_dir("/sys/class/drm")? {
        let connector = entry?.path();
        if !connector
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(&prefix))
            || fs::read_to_string(connector.join("status"))?.trim() != "connected"
        {
            continue;
        }
        let modes = fs::read_to_string(connector.join("modes"))?;
        let (width, height) = modes
            .lines()
            .next()
            .ok_or("connected DRM output has no modes")?
            .split_once('x')
            .ok_or("invalid DRM mode in sysfs")?;
        return Ok(Some([width.parse()?, height.parse()?]));
    }
    Ok(None)
}

fn find_primary(
    card: &Card<'_>,
    resources: &drm::control::ResourceHandles,
    crtc: crtc::Handle,
) -> Result<plane::Handle, Box<dyn Error>> {
    for handle in card.plane_handles()? {
        let info = card.get_plane(handle)?;
        if !resources
            .filter_crtcs(info.possible_crtcs())
            .contains(&crtc)
            || !info.formats().contains(&ARGB8888)
        {
            continue;
        }
        for (property, value) in card.get_properties(handle)?.iter() {
            let property = card.get_property(*property)?;
            if property.name() == c"type"
                && property
                    .value_type()
                    .convert_value(*value)
                    .as_enum()
                    .is_some_and(|value| value.name() == c"Primary")
            {
                return Ok(handle);
            }
        }
    }
    Err("no primary plane supports ARGB8888 on the selected CRTC".into())
}

fn add_properties<H: ResourceHandle>(
    card: &Card<'_>,
    request: &mut AtomicModeReq,
    object: H,
    properties: &[(&str, u64)],
) -> Result<(), Box<dyn Error>> {
    let object_properties = card.get_properties(object)?;
    for (name, value) in properties {
        let mut selected = None;
        for (handle, _) in object_properties.iter() {
            let property = card.get_property(*handle)?;
            if property.name().to_bytes() == name.as_bytes() {
                selected = Some(property.handle());
                break;
            }
        }
        request.add_raw_property(
            object.into(),
            selected.ok_or_else(|| format!("DRM object is missing {name}"))?,
            *value,
        );
    }
    Ok(())
}
