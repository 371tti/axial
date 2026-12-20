//! Authorized viewport and toplevel capture into client-supplied SHM or DMA-BUF storage.
mod wlr;

use super::{ClientState, DmabufContent, ProtocolState, WaylandControl};
use smithay::backend::allocator::{Buffer, Fourcc};
use smithay::{
    reexports::{
        wayland_protocols::ext::{
            image_capture_source::v1::server::{
                ext_foreign_toplevel_image_capture_source_manager_v1::{
                    self as window_manager,
                    ExtForeignToplevelImageCaptureSourceManagerV1 as Windows,
                },
                ext_image_capture_source_v1::ExtImageCaptureSourceV1 as Source,
                ext_output_image_capture_source_manager_v1::{
                    self as output_manager, ExtOutputImageCaptureSourceManagerV1 as Outputs,
                },
            },
            image_copy_capture::v1::server::{
                ext_image_copy_capture_cursor_session_v1::{
                    self as cursor, ExtImageCopyCaptureCursorSessionV1 as Cursor,
                },
                ext_image_copy_capture_frame_v1::{
                    self as frame, ExtImageCopyCaptureFrameV1 as Frame,
                },
                ext_image_copy_capture_manager_v1::{
                    self as manager, ExtImageCopyCaptureManagerV1 as Manager,
                },
                ext_image_copy_capture_session_v1::{
                    self as session, ExtImageCopyCaptureSessionV1 as Session,
                },
            },
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            protocol::{
                wl_buffer::WlBuffer,
                wl_output::{self, WlOutput},
                wl_shm::Format,
            },
        },
    },
    wayland::shm::{with_buffer_contents, with_buffer_contents_mut},
};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::{
    collections::HashMap,
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Copies {
    enabled: bool,
    outputs_locked: bool,
    pub portal: bool,
    trace: bool,
    pending: Vec<CopyRequest>,
    submitted: Vec<CopyRequest>,
    gpu: Option<CopyRequest>,
    modifiers: Vec<u64>,
    device: Option<libc::dev_t>,
    next_generation: u64,
    targets: HashMap<CaptureSource, CaptureTarget>,
    sessions: HashMap<CaptureSource, Vec<Session>>,
}

type Revision = (u64, Option<u64>);

struct CaptureTarget {
    generation: u64,
    output: Option<(super::GlobalId, smithay::output::Output)>,
    size: [u32; 2],
    viewers: Arc<()>,
}

impl Copies {
    fn constraints(&self, session: &Session, source: CaptureSource) {
        let [w, h] = self.targets[&source].size;
        session.buffer_size(w, h);
        session.shm_format(Format::Xrgb8888);
        if !self.modifiers.is_empty() {
            if let Some(device) = self.device {
                session.dmabuf_device(device.to_ne_bytes().to_vec());
            }
            let modifiers = self
                .modifiers
                .iter()
                .flat_map(|m| m.to_ne_bytes())
                .collect();
            session.dmabuf_format(Fourcc::Xrgb8888 as u32, modifiers);
        }
        session.done();
    }

    pub fn publish(
        &mut self,
        display: &DisplayHandle,
        source: CaptureSource,
        output: &smithay::output::Output,
    ) {
        if self.enabled && !(self.outputs_locked && matches!(source, CaptureSource::Physical(_))) {
            let viewers = Arc::new(());
            let view = Viewport {
                source,
                generation: Arc::downgrade(&viewers),
                output: output.clone(),
            };
            let global = display.create_global::<ProtocolState, WlOutput, _>(4, view);
            self.next_generation += 1;
            self.targets.insert(
                source,
                CaptureTarget {
                    generation: self.next_generation,
                    output: Some((global, output.clone())),
                    size: {
                        let size = super::layout::logical_size(output);
                        [size.w as u32, size.h as u32]
                    },
                    viewers,
                },
            );
        }
    }

    fn enqueue(&mut self, request: CopyRequest) {
        if request.destination.is_none() {
            let size = request.region().size;
            let valid = with_buffer_contents(&request.buffer, |_, _, data| {
                data.format == Format::Xrgb8888
                    && data.width == size.w
                    && data.height == size.h
                    && (matches!(request.frame, CopyFrame::Ext(..)) || data.stride == size.w * 4)
            });
            if !matches!(valid, Ok(true)) {
                match &request.frame {
                    CopyFrame::Ext(frame, _) => {
                        frame.failed(frame::FailureReason::BufferConstraints)
                    }
                    CopyFrame::Wlr(frame, _) => wlr::invalid_buffer(frame),
                }
                return;
            }
        }
        self.pending.retain(|r| r.frame.is_alive());
        if self.pending.len() >= 8 {
            request.frame.failed(frame::FailureReason::Unknown);
            return;
        }
        if self.trace {
            eprintln!("axial: screencopy request viewport={:?}", request.viewport);
        }
        self.pending.push(request);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptureSource {
    Physical(usize),
    Virtual(usize),
    Window(u64),
}

type SourceBinding = Option<(CaptureSource, std::sync::Weak<()>)>;

impl ProtocolState {
    pub(super) fn stop_source(&mut self, source: CaptureSource) {
        if let Some((global, _)) = self.copies.targets.remove(&source).and_then(|s| s.output) {
            self.retire_output(global);
        }
        if let Some(sessions) = self.copies.sessions.remove(&source) {
            for session in sessions.into_iter().filter(|session| session.is_alive()) {
                session.stopped();
            }
        }
        for requests in [&mut self.copies.pending, &mut self.copies.submitted] {
            requests.retain(|request| {
                if request.viewport == source {
                    if request.frame.is_alive() {
                        request.frame.failed(frame::FailureReason::Stopped);
                    }
                    false
                } else {
                    true
                }
            });
        }
    }

    pub(super) fn lock_outputs(&mut self, locked: bool) {
        self.copies.outputs_locked = locked;
        for i in 0..self.outputs.len() {
            let source = CaptureSource::Physical(i);
            if locked {
                self.stop_source(source);
            } else if self.output_globals[i].is_some() {
                self.copies.publish(&self.display, source, &self.outputs[i]);
            }
        }
    }

    fn bind_source(&self, id: CaptureSource) -> SourceBinding {
        let target = self.copies.targets.get(&id)?;
        Some((id, Arc::downgrade(&target.viewers)))
    }

    fn output_source(&self, output: &WlOutput) -> SourceBinding {
        let view = output.data::<Viewport>()?;
        self.current_source(view.source, &view.generation)
            .then(|| (view.source, view.generation.clone()))
    }

    fn current_source(&self, id: CaptureSource, key: &std::sync::Weak<()>) -> bool {
        self.copies
            .targets
            .get(&id)
            .is_some_and(|o| key.as_ptr() == Arc::as_ptr(&o.viewers))
    }
}

impl CaptureSource {
    pub fn physical(self) -> Option<usize> {
        match self {
            Self::Physical(i) => Some(i),
            Self::Virtual(_) | Self::Window(_) => None,
        }
    }

    // Virtual and window readbacks use the primary output's copy slot.
    pub fn output(self) -> usize {
        self.physical().unwrap_or(0)
    }
}

// Advance the session baseline only when the client actually receives ready.
struct Progress {
    dirty: AtomicBool,
    previous: Mutex<Option<Revision>>,
}

impl Progress {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            dirty: AtomicBool::new(true),
            previous: Mutex::default(),
        })
    }
}

struct FrameData {
    viewport: SourceBinding,
    cursor: bool,
    progress: Arc<Progress>,
    attachment: Mutex<Attachment>,
}

type Region = smithay::utils::Rectangle<i32, smithay::utils::Buffer>;

fn full_region([w, h]: [u32; 2]) -> Region {
    Region::from_size((w as i32, h as i32).into())
}

enum CopyFrame {
    Ext(Frame, Arc<Progress>),
    Wlr(wlr::Frame, Region),
}

impl CopyFrame {
    fn is_alive(&self) -> bool {
        match self {
            Self::Ext(frame, _) => frame.is_alive(),
            Self::Wlr(frame, _) => frame.is_alive(),
        }
    }

    fn dirty(&self) -> bool {
        match self {
            Self::Ext(_, progress) => progress.dirty.load(Relaxed),
            Self::Wlr(..) => true,
        }
    }

    fn set_dirty(&self, value: bool) {
        if let Self::Ext(_, progress) = self {
            progress.dirty.store(value, Relaxed);
        }
    }

    fn failed(&self, reason: frame::FailureReason) {
        match self {
            Self::Ext(frame, _) => frame.failed(reason),
            Self::Wlr(frame, _) => frame.failed(),
        }
    }

    fn ready(self, update: Update, now: Duration) {
        let hi = (now.as_secs() >> 32) as u32;
        let lo = now.as_secs() as u32;
        let nsec = now.subsec_nanos();
        match self {
            Self::Ext(frame, progress) => {
                *progress.previous.lock().expect("capture history") = update.next;
                frame.transform(wl_output::Transform::Normal);
                if let Some(region) = update.source {
                    frame.damage(region.loc.x, region.loc.y, region.size.w, region.size.h);
                }
                frame.presentation_time(hi, lo, nsec);
                frame.ready();
            }
            Self::Wlr(frame, _) => wlr::ready(&frame, hi, lo, nsec),
        }
    }
}

#[derive(Default)]
struct Update {
    next: Option<Revision>,
    source: Option<Region>,
    buffer: Option<Region>,
}

struct CopyRequest {
    update: Update,
    cursor: bool,
    viewport: CaptureSource,
    frame: CopyFrame,
    buffer: WlBuffer,
    destination: Option<Arc<DmabufContent>>,
    generation: std::sync::Weak<()>,
    size: [u32; 2],
}

impl CopyRequest {
    fn region(&self) -> Region {
        match &self.frame {
            CopyFrame::Ext(..) => full_region(self.size),
            CopyFrame::Wlr(_, region) => *region,
        }
    }

    fn ready_to_copy(&self) -> bool {
        self.frame.is_alive()
            && (self.frame.dirty()
                || (self.destination.is_none()
                    && !matches!(self.viewport, CaptureSource::Window(_))
                    && self.update.buffer.is_some()))
    }

    fn readback(&self, source: CaptureSource) -> bool {
        self.viewport == source && self.destination.is_none() && self.ready_to_copy()
    }
}

struct Capture {
    progress: Arc<Progress>,
    cursor: bool,
    viewport: SourceBinding,
    current: Mutex<Option<Frame>>,
}
#[derive(Default)]
struct Attachment {
    damage: Option<Region>,
    buffer: Option<WlBuffer>,
    captured: bool,
}

pub(super) fn identify(client: &Client, pid: u32) {
    let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) else {
        return;
    };
    let access = match exe.to_str() {
        Some("/usr/lib/xdg-desktop-portal-wlr") => Access::Portal,
        Some("/usr/bin/grim") => Access::Grim,
        _ => return,
    };
    client
        .get_data::<ClientState>()
        .expect("client has initialized protocol state")
        .capture
        .set(access)
        .expect("client capture access is assigned once");
}

bind_global!(Outputs, |client| matches!(
    access(&client),
    Some(Access::Portal | Access::View(_))
));
bind_global!(Manager, |client| matches!(
    access(&client),
    Some(Access::Portal | Access::View(_))
));
bind_global!(Windows, |client| matches!(
    access(&client),
    Some(Access::Portal)
));
// The portal uses ext-image-copy-capture. Its wlr backend requires v2,
// while the single-viewport screenshot connection only needs v1.
bind_global!(wlr::Manager, |client| matches!(
    access(&client),
    Some(Access::View(_) | Access::Grim)
));

impl Dispatch<Windows, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Windows,
        req: window_manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use smithay::wayland::foreign_toplevel_list::ForeignToplevelHandle;
        if let window_manager::Request::CreateSource {
            source,
            toplevel_handle,
        } = req
        {
            let binding = ForeignToplevelHandle::from_resource(&toplevel_handle)
                .filter(|h| !h.is_closed())
                .and_then(|h| {
                    state.bind_source(CaptureSource::Window(*h.user_data().get::<u64>()?))
                });
            init.init(source, binding);
        }
    }
}

impl Dispatch<Outputs, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Outputs,
        req: output_manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let output_manager::Request::CreateSource { source, output } = req {
            init.init(source, state.output_source(&output));
        }
    }
}
smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [Source: SourceBinding] => super::Ignore);
impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        manager: &Manager,
        req: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match req {
            manager::Request::CreateSession {
                session,
                source,
                options,
            } => {
                let Ok(options) = options.into_result() else {
                    manager.post_error(manager::Error::InvalidOption, "invalid capture options");
                    return;
                };
                let viewport = source
                    .data::<SourceBinding>()
                    .expect("capture source has a binding")
                    .clone();
                let session = init.init(
                    session,
                    Capture {
                        cursor: options.contains(manager::Options::PaintCursors),
                        viewport: viewport.clone(),
                        current: Mutex::default(),
                        progress: Progress::new(),
                    },
                );
                let Some((viewport, _)) = viewport.filter(|(v, g)| state.current_source(*v, g))
                else {
                    session.stopped();
                    return;
                };
                state
                    .copies
                    .sessions
                    .entry(viewport)
                    .or_default()
                    .push(session.clone());
                state.copies.constraints(&session, viewport);
            }
            manager::Request::CreatePointerCursorSession { session, .. } => {
                init.init(session, Mutex::new(false));
            }
            _ => {}
        }
    }
}
impl Dispatch<Cursor, Mutex<bool>> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        cursor: &Cursor,
        req: cursor::Request,
        used: &Mutex<bool>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let cursor::Request::GetCaptureSession { session } = req {
            let session = init.init(
                session,
                Capture {
                    viewport: None,
                    cursor: false,
                    current: Mutex::default(),
                    progress: Progress::new(),
                },
            );
            if std::mem::replace(
                &mut *used.lock().expect("shared state mutex is not poisoned"),
                true,
            ) {
                cursor.post_error(cursor::Error::DuplicateSession, "duplicate cursor session");
            }
            session.stopped();
        }
    }
}
impl Dispatch<Session, Capture> for ProtocolState {
    fn destroyed(
        state: &mut Self,
        _: smithay::reexports::wayland_server::backend::ClientId,
        session: &Session,
        data: &Capture,
    ) {
        if let Some((id, _)) = &data.viewport
            && let Some(sessions) = state.copies.sessions.get_mut(id)
        {
            sessions.retain(|s| s != session);
        }
    }

    fn request(
        _: &mut Self,
        _: &Client,
        session: &Session,
        req: session::Request,
        data: &Capture,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let session::Request::CreateFrame { frame } = req {
            let mut current = data
                .current
                .lock()
                .expect("shared state mutex is not poisoned");
            if current.as_ref().is_some_and(Resource::is_alive) {
                session.post_error(session::Error::DuplicateFrame, "previous frame still alive");
                return;
            }
            *current = Some(init.init(
                frame,
                FrameData {
                    viewport: data.viewport.clone(),
                    cursor: data.cursor,
                    progress: data.progress.clone(),
                    attachment: Mutex::default(),
                },
            ));
        }
    }
}
impl Dispatch<Frame, FrameData> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &Frame,
        req: frame::Request,
        FrameData {
            viewport,
            cursor,
            progress,
            attachment,
        }: &FrameData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let mut data = attachment
            .lock()
            .expect("shared state mutex is not poisoned");
        if matches!(req, frame::Request::Destroy) {
            return;
        }
        if data.captured {
            frame.post_error(frame::Error::AlreadyCaptured, "capture already requested");
            return;
        }
        match req {
            frame::Request::AttachBuffer { buffer } => data.buffer = Some(buffer),
            frame::Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } if x < 0 || y < 0 || width <= 0 || height <= 0 => {
                frame.post_error(frame::Error::InvalidBufferDamage, "invalid damage")
            }
            frame::Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                let region = Region::new(
                    (x, y).into(),
                    (width.min(i32::MAX - x), height.min(i32::MAX - y)).into(),
                );
                data.damage = Some(data.damage.map_or(region, |old| old.merge(region)));
            }
            frame::Request::Capture => {
                data.captured = true;
                let Some(buffer) = data.buffer.take() else {
                    frame.post_error(frame::Error::NoBuffer, "missing buffer");
                    return;
                };
                let Some((viewport, generation)) = viewport
                    .as_ref()
                    .filter(|(v, g)| state.current_source(*v, g))
                else {
                    frame.failed(frame::FailureReason::Stopped);
                    return;
                };
                let destination = if let Ok(dma) = smithay::wayland::dmabuf::get_dmabuf(&buffer) {
                    let format = dma.format();
                    let [w, h] = state.copies.targets[viewport].size;
                    if format.code != Fourcc::Xrgb8888
                        || !state.copies.modifiers.contains(&format.modifier.into())
                        || dma.size().w != w as i32
                        || dma.size().h != h as i32
                    {
                        frame.failed(frame::FailureReason::BufferConstraints);
                        return;
                    }
                    Some(state.dmabuf_leases.attach(buffer.clone(), dma.clone()))
                } else {
                    None
                };
                state.copies.enqueue(CopyRequest {
                    update: Update {
                        buffer: data.damage,
                        ..Default::default()
                    },
                    viewport: *viewport,
                    cursor: *cursor,
                    frame: CopyFrame::Ext(frame.clone(), progress.clone()),
                    buffer,
                    destination,
                    generation: generation.clone(),
                    size: state.copies.targets[viewport].size,
                });
            }
            _ => {}
        }
    }
}

impl WaylandControl {
    pub fn enable_screencopy(
        &mut self,
        portal: bool,
        modifiers: &[u64],
        device: Option<(u32, u32)>,
    ) {
        self.state.copies.modifiers = modifiers.to_vec();
        self.state.copies.device = device.map(|(major, minor)| libc::makedev(major, minor));
        self.state.copies.portal = portal;
        if portal {
            self.state
                .display
                .create_global::<ProtocolState, Windows, _>(1, ());
        }
        self.state.copies.enabled = true;
        for (i, output) in self.state.outputs.iter().enumerate() {
            self.state
                .copies
                .publish(&self.state.display, CaptureSource::Physical(i), output);
        }
        self.state.copies.trace =
            std::env::var_os("AXIAL_CAPTURE_TRACE").as_deref() == Some("1".as_ref());
        self.state
            .display
            .create_global::<ProtocolState, Outputs, _>(1, ());
        self.state
            .display
            .create_global::<ProtocolState, Manager, _>(1, ());
        self.state
            .display
            .create_global::<ProtocolState, wlr::Manager, _>(1, ());
    }

    pub fn window_capture_enabled(&self) -> bool {
        self.state.copies.portal
    }

    pub fn update_window_source(&mut self, root: &super::WlSurface, id: u64, size: [u32; 2]) {
        let Some(mapped) = self.state.foreign_toplevel_handles.get(&root.id()) else {
            return;
        };
        mapped.list.user_data().insert_if_missing(|| id);
        let source = CaptureSource::Window(id);
        let copies = &mut self.state.copies;
        let target = copies
            .targets
            .entry(source)
            .or_insert_with(|| CaptureTarget {
                size,
                generation: 0,
                output: None,
                viewers: Arc::new(()),
            });
        if target.size != size {
            target.size = size;
            if let Some(sessions) = copies.sessions.get(&source) {
                for session in sessions {
                    copies.constraints(session, source);
                }
            }
            for req in copies.pending.extract_if(.., |r| r.viewport == source) {
                req.frame.failed(frame::FailureReason::BufferConstraints);
            }
        }
    }

    pub fn pending_window(&self, shm_available: bool) -> Option<u64> {
        self.state
            .copies
            .pending
            .iter()
            .find_map(|r| match r.viewport {
                CaptureSource::Window(id)
                    if r.ready_to_copy() && (r.destination.is_some() || shm_available) =>
                {
                    Some(id)
                }
                _ => None,
            })
    }

    /// A new publication (including unlock or reconnect) invalidates prior input.
    pub fn capture_generation(&self, source: CaptureSource) -> Option<u64> {
        self.state.copies.targets.get(&source).map(|t| t.generation)
    }

    pub fn viewport_socket(&mut self, source: CaptureSource) -> std::io::Result<(OwnedFd, String)> {
        let target = self
            .state
            .copies
            .targets
            .get(&source)
            .ok_or_else(|| std::io::Error::other("viewport unavailable or capture disabled"))?;
        let (_, output) = target
            .output
            .as_ref()
            .ok_or_else(|| std::io::Error::other("not a viewport"))?;
        let name = output.name();
        let access = Access::View(target.viewers.clone());
        Ok((self.capture_socket(access)?, name))
    }

    pub fn capture_in_use(&self, source: CaptureSource) -> bool {
        let copies = &self.state.copies;
        copies
            .targets
            .get(&source)
            .is_some_and(|o| Arc::strong_count(&o.viewers) > 1)
            || copies.sessions.get(&source).is_some_and(|s| !s.is_empty())
            || copies
                .pending
                .iter()
                .chain(&copies.submitted)
                .chain(&copies.gpu)
                .any(|r| r.viewport == source && r.frame.is_alive())
    }

    fn capture_socket(&mut self, access: Access) -> std::io::Result<OwnedFd> {
        if self.clients.len() >= super::MAX_CLIENTS {
            return Err(std::io::Error::other("Wayland client limit reached"));
        }
        let (server, peer) = UnixStream::pair()?;
        let data = ClientState {
            capture: access.into(),
            ..Default::default()
        };
        let client = self
            .state
            .display
            .insert_client(server, std::sync::Arc::new(data))?;
        self.clients.push_back(client.id());
        Ok(peer.into())
    }

    pub fn captures_cursors(&self, source: CaptureSource) -> bool {
        self.sessions(source).any(|s| s.cursor)
    }

    fn sessions(&self, source: CaptureSource) -> impl Iterator<Item = &Capture> {
        self.state
            .copies
            .sessions
            .get(&source)
            .into_iter()
            .flatten()
            .map(|session| {
                session
                    .data::<Capture>()
                    .expect("capture session has capture state")
            })
    }

    pub fn damage_captures(&self, source: CaptureSource, cursor_only: bool) {
        for session in self.sessions(source) {
            if !cursor_only || session.cursor {
                session.progress.dirty.store(true, Relaxed);
            }
        }
    }

    pub fn waiting_for_copy(&self, source: CaptureSource) -> bool {
        self.state
            .copies
            .pending
            .iter()
            .any(|r| r.viewport == source && r.frame.is_alive())
    }

    pub fn offscreen_pending(&self, source: CaptureSource, can_read: bool) -> bool {
        self.state.copies.pending.iter().any(|r| {
            r.viewport == source
                && r.ready_to_copy()
                && (r.destination.is_some()
                    || can_read && !(r.cursor && source.physical().is_some()))
        })
    }

    pub fn scanout_pending(&self, index: usize) -> bool {
        self.state
            .copies
            .pending
            .iter()
            .any(|r| r.cursor && r.readback(CaptureSource::Physical(index)))
    }

    // Called once after scheduling. The single GPU submission owns at most one
    // DMA-BUF destination. Readbacks may share pixels only with matching cursors.
    pub fn begin_copy(&mut self, source: CaptureSource, offscreen: bool) -> Option<bool> {
        let copies = &mut self.state.copies;
        if offscreen
            && let Some(index) = copies
                .pending
                .iter()
                .position(|r| r.viewport == source && r.destination.is_some() && r.ready_to_copy())
        {
            let req = copies.pending.remove(index);
            req.frame.set_dirty(false);
            let cursor = req.cursor;
            copies.gpu = Some(req);
            return Some(cursor);
        }
        let mut cursor = match source {
            CaptureSource::Physical(_) => Some(!offscreen),
            _ => None,
        };
        let mut selected = None;
        for req in copies.pending.extract_if(.., |r| {
            r.readback(source) && *cursor.get_or_insert(r.cursor) == r.cursor
        }) {
            req.frame.set_dirty(false);
            selected = Some(req.cursor);
            copies.submitted.push(req);
        }
        selected
    }

    pub fn gpu_destination(&self) -> Option<&Arc<DmabufContent>> {
        self.state.copies.gpu.as_ref()?.destination.as_ref()
    }

    // Only for a rejected submission. A pending flip can still own the SHM
    // recipients on this output while an unrelated DMA-BUF copy fails.
    pub fn fail_copy(&mut self, source: CaptureSource) {
        if self.state.copies.gpu.is_some() {
            self.finish_gpu_copy(None);
        } else {
            self.finish_screencopy(source.output(), None);
        }
    }

    pub fn finish_gpu_copy(&mut self, timestamp: Option<Duration>) {
        let Some(req) = self.state.copies.gpu.take() else {
            return;
        };
        if !req.frame.is_alive() {
            req.frame.set_dirty(true);
            return;
        }
        if !self.state.current_source(req.viewport, &req.generation) {
            req.frame.failed(frame::FailureReason::Stopped);
        } else if let Some(now) = timestamp.filter(|_| req.buffer.is_alive()) {
            req.frame.ready(req.update, now);
        } else {
            req.frame.set_dirty(true);
            req.frame.failed(frame::FailureReason::Unknown);
        }
    }

    // ext clients report accumulated damage since this particular destination
    // was last used. Its union with session damage is sufficient even for a pool.
    pub fn copy_region(
        &mut self,
        source: CaptureSource,
        next: Revision,
        changes: impl Fn(Revision) -> Option<[u32; 4]>,
    ) -> Option<[u32; 4]> {
        let copies = &mut self.state.copies;
        let jobs = if copies.gpu.is_some() {
            copies.gpu.as_mut_slice()
        } else {
            &mut copies.submitted[..]
        };
        jobs.iter_mut()
            .filter(|job| job.viewport == source)
            .map(|job| {
                let CopyFrame::Ext(_, progress) = &job.frame else {
                    return job.region();
                };
                let full = full_region(job.size);
                // Only ready() installs the replacement. An interrupted copy
                // leaves no usable baseline for the next destination.
                let previous = progress.previous.lock().expect("capture history").take();
                job.update.next = Some(next);
                job.update.source = match previous {
                    None => Some(full),
                    Some(revision) => changes(revision).map(|[x, y, w, h]| {
                        Region::new((x as i32, y as i32).into(), (w as i32, h as i32).into())
                    }),
                };
                let area = job
                    .update
                    .buffer
                    .and_then(|r| full.intersection(r))
                    .into_iter()
                    .chain(job.update.source)
                    .reduce(Region::merge)
                    .unwrap_or(full);
                job.update.buffer = Some(area);
                area
            })
            .reduce(Region::merge)
            .map(|r| {
                [
                    r.loc.x as u32,
                    r.loc.y as u32,
                    r.size.w as u32,
                    r.size.h as u32,
                ]
            })
    }

    pub fn finish_screencopy(
        &mut self,
        output: usize,
        pixels: Option<([u32; 4], &[u8], Duration)>,
    ) {
        for req in self
            .state
            .copies
            .submitted
            .extract_if(.., |r| r.viewport.output() == output)
        {
            if !req.frame.is_alive() {
                req.frame.set_dirty(true);
                continue;
            }
            let destination = req.region();
            let region = req.update.buffer.unwrap_or(destination);
            let Some(([sx, sy, w, _], src, now)) = pixels.filter(|&([x, y, w, h], src, _)| {
                let source = Region::new((x as i32, y as i32).into(), (w as i32, h as i32).into());
                req.buffer.is_alive()
                    && source.contains_rect(region)
                    && destination.contains_rect(region)
                    && src.len() == w as usize * h as usize * 4
            }) else {
                req.frame.failed(frame::FailureReason::Unknown);
                req.frame.set_dirty(true);
                continue;
            };
            let pitch = w as usize * 4;
            let row = region.size.w as usize * 4;
            let x = (region.loc.x as usize - sx as usize) * 4;
            let y = region.loc.y as usize - sy as usize;
            let offset = region.loc - destination.loc;
            let copied = with_buffer_contents_mut(&req.buffer, |dst, _, data| {
                let lines = src.chunks_exact(pitch).skip(y).take(region.size.h as usize);
                for (y, line) in lines.enumerate() {
                    let offset = data.offset as usize
                        + (offset.y as usize + y) * data.stride as usize
                        + offset.x as usize * 4;
                    // SAFETY: Smithay validates the pool extent at creation. Enqueue
                    // matched immutable SHM dimensions to the clipped source region.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            line[x..x + row].as_ptr(),
                            dst.add(offset),
                            row,
                        );
                    }
                }
            });
            if copied.is_err() {
                req.frame.failed(frame::FailureReason::Unknown);
                req.frame.set_dirty(true);
                continue;
            }
            if self.state.copies.trace {
                eprintln!(
                    "axial: screencopy ready viewport={:?} timestamp_ns={}",
                    req.viewport,
                    now.as_nanos()
                );
            }
            req.frame.ready(req.update, now);
        }
    }
}

// Capture clients see only the permitted outputs, independent of the desktop layout.
#[derive(Clone)]
struct Viewport {
    source: CaptureSource,
    generation: std::sync::Weak<()>,
    output: smithay::output::Output,
}

pub(super) fn access(client: &Client) -> Option<&Access> {
    client.get_data::<ClientState>()?.capture.get()
}

#[derive(Debug)]
pub(super) enum Access {
    Portal,
    Grim,
    View(Arc<()>),
}

// Only standalone grim composes multiple physical outputs in one image.
fn capture_position(client: &Client, output: &smithay::output::Output) -> (i32, i32) {
    if matches!(access(client), Some(Access::Grim)) {
        output.current_location().into()
    } else {
        (0, 0)
    }
}

impl GlobalDispatch<WlOutput, Viewport> for ProtocolState {
    fn can_view(client: Client, view: &Viewport) -> bool {
        match access(&client) {
            Some(Access::Portal) => true,
            Some(Access::Grim) => matches!(view.source, CaptureSource::Physical(_)),
            Some(Access::View(lease)) => Arc::as_ptr(lease) == view.generation.as_ptr(),
            None => false,
        }
    }

    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        id: New<WlOutput>,
        view: &Viewport,
        init: &mut DataInit<'_, Self>,
    ) {
        let output = init.init(id, view.clone());
        let mode = view
            .output
            .current_mode()
            .expect("output has a current mode");
        let size = super::layout::logical_size(&view.output);
        let (x, y) = capture_position(client, &view.output);
        output.geometry(
            x,
            y,
            0,
            0,
            wl_output::Subpixel::Unknown,
            "Axial".into(),
            view.output.name(),
            wl_output::Transform::Normal,
        );
        output.mode(
            wl_output::Mode::Current | wl_output::Mode::Preferred,
            size.w,
            size.h,
            mode.refresh,
        );
        if output.version() >= 4 {
            output.name(view.output.name());
            output.description(view.output.description());
        }
        if output.version() >= 2 {
            output.scale(1);
            output.done();
        }
    }
}

smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [WlOutput: Viewport] => super::Ignore);

use smithay::{
    reexports::{
        wayland_protocols::xdg::xdg_output::zv1::server::{
            zxdg_output_manager_v1::{self as xdg, ZxdgOutputManagerV1 as XdgOutputs},
            zxdg_output_v1::ZxdgOutputV1,
        },
        wayland_server::{delegate_dispatch, delegate_global_dispatch},
    },
    wayland::output::{OutputManagerState, OutputUserData, WlOutputData, XdgOutputUserData},
};

// Delegate Smithay's desktop outputs while filtering out private capture clients.
impl GlobalDispatch<WlOutput, WlOutputData> for ProtocolState {
    fn can_view(client: Client, _: &WlOutputData) -> bool {
        access(&client).is_none()
    }
    fn bind(
        state: &mut Self,
        handle: &DisplayHandle,
        client: &Client,
        id: New<WlOutput>,
        data: &WlOutputData,
        init: &mut DataInit<'_, Self>,
    ) {
        <OutputManagerState as GlobalDispatch<WlOutput, WlOutputData, Self>>::bind(
            state, handle, client, id, data, init,
        );
    }
}
delegate_dispatch!(ProtocolState: [WlOutput: OutputUserData] => OutputManagerState);
delegate_global_dispatch!(ProtocolState: [XdgOutputs: ()] => OutputManagerState);

delegate_dispatch!(ProtocolState: [ZxdgOutputV1: XdgOutputUserData] => OutputManagerState);

// Capture clients see upright outputs. Normal desktop
// clients receive the live layout and subsequent changes from Smithay.
impl Dispatch<XdgOutputs, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &XdgOutputs,
        request: xdg::Request,
        data: &(),
        handle: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg::Request::GetXdgOutput { id, output } if output.data::<Viewport>().is_some() => {
                let view = &output
                    .data::<Viewport>()
                    .expect("output has viewport metadata")
                    .output;
                let xdg = init.init(id, ());
                let size = super::layout::logical_size(view);
                let (x, y) = capture_position(client, view);
                xdg.logical_position(x, y);
                xdg.logical_size(size.w, size.h);
                if xdg.version() >= 2 {
                    xdg.name(view.name());
                    xdg.description(view.description());
                }
                if xdg.version() < 3 || output.version() < 2 {
                    xdg.done();
                } else {
                    output.done();
                }
            }
            other => <OutputManagerState as Dispatch<XdgOutputs, (), Self>>::request(
                state, client, manager, other, data, handle, init,
            ),
        }
    }
}
smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [ZxdgOutputV1: ()] => super::Ignore);

pub(super) fn desktop_outputs(handle: &DisplayHandle) {
    handle.create_global::<ProtocolState, XdgOutputs, _>(3, ());
}
