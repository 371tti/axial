//! Authorized viewport and toplevel capture into client-supplied SHM or DMA-BUF storage.
mod pointer;
mod wlr;
pub use pointer::CursorImage;

use super::{ClientState, DmabufContent, ProtocolState, WaylandControl};
use axial_core::damage::{Changes, Revision};
use smallvec::SmallVec;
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
use std::rc::{Rc, Weak};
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
    cursors: HashMap<CaptureSource, pointer::Stream>,
    refresh_cursors: bool,
    outputs_locked: bool,
    pub portal: bool,
    trace: bool,
    pending: Vec<CopyRequest>,
    modifiers: Vec<u64>,
    device: Option<libc::dev_t>,
    next_generation: u64,
    targets: HashMap<CaptureSource, CaptureTarget>,
    // Only subscribed sources. Cursor motion must not visit every published window.
    sessions: HashMap<CaptureSource, Vec<Session>>,
}

/// One submission owns all its recipients until GPU completion or presentation.
pub struct CopyBatch {
    source: CaptureSource,
    requests: Vec<CopyRequest>,
}

#[derive(Default)]
struct CaptureTarget {
    generation: u64,
    output: Option<(super::GlobalId, smithay::output::Output)>,
    size: [u32; 2],
    viewers: Arc<()>,
    // Stop SHM recipients immediately. DMA-BUF must wait for the GPU fence.
    readbacks: Vec<Weak<CopyFrame>>,
    dma: Weak<CopyFrame>,
}

impl Copies {
    fn constraints(&self, session: &Session, source: CaptureSource) {
        let [w, h] = self.targets[&source].size;
        if w == 0 {
            return;
        } // Paused until the pointer first intersects the source.
        session.buffer_size(w, h);
        session.shm_format(source.shm_format());
        if !source.is_cursor() && !self.modifiers.is_empty() {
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

    fn resize(&mut self, source: CaptureSource, size: [u32; 2]) {
        let target = self.targets.entry(source).or_default();
        if target.size == size {
            return;
        }
        target.size = size;
        if let Some(sessions) = self.sessions.get(&source) {
            for session in sessions {
                self.constraints(session, source);
            }
        }
        for req in self.pending.extract_if(.., |r| r.viewport == source) {
            if req.frame.is_alive() {
                req.frame.failed(frame::FailureReason::BufferConstraints);
            }
        }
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
                binding: Some((source, Arc::downgrade(&viewers))),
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
                    ..Default::default()
                },
            );
        }
    }

    fn enqueue(&mut self, request: CopyRequest) {
        if request.destination.is_none() {
            let size = request.region().size;
            let valid = with_buffer_contents(&request.buffer, |_, _, data| {
                data.format == request.viewport.shm_format()
                    && data.width == size.w
                    && data.height == size.h
                    && (matches!(*request.frame, CopyFrame::Ext(..)) || data.stride == size.w * 4)
            });
            if !matches!(valid, Ok(true)) {
                match &*request.frame {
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
    Cursor(u64),
}

type SourceBinding = Option<(CaptureSource, std::sync::Weak<()>)>;

impl ProtocolState {
    pub(super) fn stop_source(&mut self, source: CaptureSource) {
        self.stop_cursors(source);
        let Some(target) = self.copies.targets.remove(&source) else {
            return;
        };
        if let Some((global, _)) = target.output {
            self.retire_output(global);
        }
        if let Some(sessions) = self.copies.sessions.remove(&source) {
            for session in sessions.into_iter().filter(Resource::is_alive) {
                session.stopped();
            }
        }
        for req in self.copies.pending.extract_if(.., |r| r.viewport == source) {
            if req.frame.is_alive() {
                req.frame.failed(frame::FailureReason::Stopped);
            }
        }
        for frame in target.readbacks.iter().filter_map(Weak::upgrade) {
            if frame.is_alive() {
                frame.failed(frame::FailureReason::Stopped);
            }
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
        let (source, generation) = output.data::<Viewport>()?.binding.as_ref()?;
        self.current_source(*source, generation)
            .then(|| (*source, generation.clone()))
    }

    fn current_source(&self, id: CaptureSource, key: &std::sync::Weak<()>) -> bool {
        self.copies
            .targets
            .get(&id)
            .is_some_and(|o| key.as_ptr() == Arc::as_ptr(&o.viewers))
    }
}

impl CaptureSource {
    pub fn is_cursor(self) -> bool {
        matches!(self, Self::Cursor(_))
    }

    fn shm_format(self) -> Format {
        if self.is_cursor() {
            Format::Argb8888
        } else {
            Format::Xrgb8888
        }
    }

    pub fn physical(self) -> Option<usize> {
        match self {
            Self::Physical(i) => Some(i),
            Self::Virtual(_) | Self::Window(_) | Self::Cursor(_) => None,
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

type Rectangles = SmallVec<[[u32; 4]; 1]>;
type Pixels<'a> = &'a [([u32; 4], std::borrow::Cow<'a, [u8]>)];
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

    fn ready(&self, update: Update, now: Duration) {
        let hi = (now.as_secs() >> 32) as u32;
        let lo = now.as_secs() as u32;
        let nsec = now.subsec_nanos();
        match self {
            Self::Ext(frame, progress) => {
                *progress.previous.lock().expect("capture history") = update.next;
                frame.transform(wl_output::Transform::Normal);
                for [x, y, r, b] in update.source {
                    frame.damage(x as i32, y as i32, (r - x) as i32, (b - y) as i32);
                }
                frame.presentation_time(hi, lo, nsec);
                frame.ready();
            }
            Self::Wlr(frame, _) => wlr::ready(frame, hi, lo, nsec),
        }
    }
}

#[derive(Default)]
struct Update {
    next: Option<Revision>,
    source: Rectangles,
    buffer: Rectangles,
}

struct CopyRequest {
    update: Update,
    cursor: bool,
    viewport: CaptureSource,
    frame: Rc<CopyFrame>,
    buffer: WlBuffer,
    destination: Option<Arc<DmabufContent>>,
    generation: std::sync::Weak<()>,
    size: [u32; 2],
}

impl CopyRequest {
    fn region(&self) -> Region {
        match &*self.frame {
            CopyFrame::Ext(..) => full_region(self.size),
            CopyFrame::Wlr(_, region) => *region,
        }
    }

    fn ready_to_copy(&self) -> bool {
        self.frame.is_alive()
            && (self.frame.dirty()
                || (self.destination.is_none()
                    && matches!(
                        self.viewport,
                        CaptureSource::Physical(_) | CaptureSource::Virtual(_)
                    )
                    && !self.update.buffer.is_empty()))
    }

    fn eligible(&self, pass: CapturePass) -> bool {
        pass.accepts(self.viewport, self.cursor, self.destination.is_some()) && self.ready_to_copy()
    }
}

/// The scheduler and the submission point must agree about the readback slot.
/// Only a full physical image with cursors can ride the display submission.
#[derive(Clone, Copy)]
pub enum CapturePass {
    Display,
    Offscreen { can_read: bool },
}

impl CapturePass {
    fn accepts(self, source: CaptureSource, cursor: bool, dma: bool) -> bool {
        let display = source.physical().is_some() && cursor && !dma;
        match self {
            Self::Display => display,
            Self::Offscreen { can_read } => !display && (dma || can_read),
        }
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
    damage: super::damage::Pending,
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
                state.new_capture(
                    init,
                    session,
                    binding(&source),
                    options.contains(manager::Options::PaintCursors),
                    Progress::new(),
                );
            }
            manager::Request::CreatePointerCursorSession {
                session,
                source,
                pointer,
            } => {
                state.new_cursor(init, session, binding(&source), pointer);
            }
            _ => {}
        }
    }
}

fn binding(source: &Source) -> SourceBinding {
    source
        .data::<SourceBinding>()
        .expect("capture source has a binding")
        .clone()
}

impl ProtocolState {
    fn new_capture(
        &mut self,
        init: &mut DataInit<'_, Self>,
        session: New<Session>,
        viewport: SourceBinding,
        cursor: bool,
        progress: Arc<Progress>,
    ) {
        let session = init.init(
            session,
            Capture {
                cursor,
                viewport: viewport.clone(),
                current: Mutex::default(),
                progress,
            },
        );
        let Some((id, _)) = viewport.filter(|(v, g)| self.current_source(*v, g)) else {
            session.stopped();
            return;
        };
        self.copies.constraints(&session, id);
        self.copies.sessions.entry(id).or_default().push(session);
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
            if sessions.is_empty() {
                state.copies.sessions.remove(id);
            }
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
    fn destroyed(
        state: &mut Self,
        _: smithay::reexports::wayland_server::backend::ClientId,
        frame: &Frame,
        _: &FrameData,
    ) {
        state
            .copies
            .pending
            .retain(|r| !matches!(&*r.frame, CopyFrame::Ext(f, _) if f == frame));
    }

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
                data.damage.add(x, y, width, height);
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
                let size = state.copies.targets[viewport].size;
                let destination = if let Ok(dma) = smithay::wayland::dmabuf::get_dmabuf(&buffer) {
                    let format = dma.format();
                    let [w, h] = size;
                    if viewport.is_cursor()
                        || format.code != Fourcc::Xrgb8888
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
                        buffer: std::mem::take(&mut data.damage).clipped(size).collect(),
                        ..Default::default()
                    },
                    viewport: *viewport,
                    cursor: *cursor,
                    frame: Rc::new(CopyFrame::Ext(frame.clone(), progress.clone())),
                    buffer,
                    destination,
                    generation: generation.clone(),
                    size,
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
        self.state.copies.resize(source, size);
    }

    pub fn pending_capture(&self, can_read: bool) -> Option<CaptureSource> {
        self.state
            .copies
            .pending
            .iter()
            .find(|r| {
                matches!(
                    r.viewport,
                    CaptureSource::Window(_) | CaptureSource::Cursor(_)
                ) && r.eligible(CapturePass::Offscreen { can_read })
            })
            .map(|r| r.viewport)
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
        copies.sessions.contains_key(&source)
            || copies.targets.get(&source).is_some_and(|o| {
                Arc::strong_count(&o.viewers) > 1
                    || o.readbacks
                        .iter()
                        .chain([&o.dma])
                        .filter_map(Weak::upgrade)
                        .any(|f| f.is_alive())
            })
            || self.copy_request(source).is_some()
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

    pub fn damage_window_cursors(&self) {
        for &source in self.state.copies.sessions.keys() {
            if matches!(source, CaptureSource::Window(_)) {
                self.damage_captures(source, true);
            }
        }
    }

    /// Identity of the capture, so re-requesting a callback cannot re-use it.
    pub fn copy_request(
        &self,
        source: CaptureSource,
    ) -> Option<smithay::reexports::wayland_server::backend::ObjectId> {
        let request = self
            .state
            .copies
            .pending
            .iter()
            .find(|r| r.viewport == source && r.frame.is_alive())?;
        Some(match request.frame.as_ref() {
            CopyFrame::Ext(frame, _) => frame.id(),
            CopyFrame::Wlr(frame, _) => frame.id(),
        })
    }

    pub fn capture_pending(&self, source: CaptureSource, pass: CapturePass, local: bool) -> bool {
        (local && pass.accepts(source, true, false))
            || self
                .state
                .copies
                .pending
                .iter()
                .any(|r| r.viewport == source && r.eligible(pass))
    }

    // Serve the oldest eligible request. DMA-BUF takes one destination, SHM
    // recipients with matching cursor settings can share a readback.
    pub fn begin_copy(&mut self, source: CaptureSource, pass: CapturePass) -> CopyBatch {
        let copies = &mut self.state.copies;
        let mut requests = Vec::new();
        if let Some(index) = copies
            .pending
            .iter()
            .position(|r| r.viewport == source && r.eligible(pass))
        {
            let first = copies.pending.remove(index);
            if let Some(stream) = copies.cursors.get(&source) {
                stream.begin_copy();
            }
            let target = copies
                .targets
                .get_mut(&source)
                .expect("published capture source");
            let dma = first.destination.is_some();
            let cursor = first.cursor;
            requests.push(first);
            if dma {
                target.dma = Rc::downgrade(&requests[0].frame);
            } else {
                requests.extend(copies.pending.extract_if(index.., |r| {
                    r.viewport == source
                        && r.destination.is_none()
                        && r.cursor == cursor
                        && r.ready_to_copy()
                }));
                target.readbacks.retain(|f| f.strong_count() != 0);
                target
                    .readbacks
                    .extend(requests.iter().map(|req| Rc::downgrade(&req.frame)));
            }
            for req in &requests {
                req.frame.set_dirty(false);
            }
        }
        CopyBatch { source, requests }
    }
}

impl CopyBatch {
    pub fn source(&self) -> CaptureSource {
        self.source
    }

    pub fn can_share_local(&self, pass: CapturePass) -> bool {
        pass.accepts(self.source, true, false)
            && self.gpu_destination().is_none()
            && self.cursor() != Some(false)
    }

    pub fn cursor(&self) -> Option<bool> {
        self.requests.first().map(|req| req.cursor)
    }

    pub fn gpu_destination(&self) -> Option<&Arc<DmabufContent>> {
        self.requests.first()?.destination.as_ref()
    }

    pub fn screenshot_only(&self) -> bool {
        self.requests
            .iter()
            .all(|r| matches!(*r.frame, CopyFrame::Wlr(..)))
    }

    // ext clients report accumulated damage since this particular destination
    // was last used. Its union with session damage is sufficient even for a pool.
    pub fn copy_regions(&mut self, changes: &Changes<'_>) -> Rectangles {
        let mut areas = Rectangles::new();
        for job in &mut self.requests {
            let CopyFrame::Ext(_, progress) = &*job.frame else {
                let r = job.region();
                let end = r.loc + r.size;
                areas.push([r.loc.x as u32, r.loc.y as u32, end.x as u32, end.y as u32]);
                continue;
            };
            // Only ready() installs the replacement. An interrupted copy
            // leaves no usable baseline for the next destination.
            let previous = progress.previous.lock().expect("capture history").take();
            job.update.next = Some(changes.revision());
            job.update.source = changes.damage(previous).into_rects();
            if job.update.source.is_empty() && job.update.buffer.is_empty() {
                areas.push([0, 0, job.size[0], job.size[1]]);
            }
            areas.extend_from_slice(&job.update.source);
            areas.append(&mut job.update.buffer);
        }
        areas
    }
}

impl WaylandControl {
    pub fn finish_copy(
        &self,
        batch: CopyBatch,
        timestamp: Option<Duration>,
        pixels: Option<Pixels<'_>>,
    ) {
        for req in batch.requests {
            if !req.frame.is_alive() {
                req.frame.set_dirty(true);
                continue;
            }
            if !self.state.current_source(req.viewport, &req.generation) {
                // stop_source already failed SHM recipients.
                if req.destination.is_some() {
                    req.frame.failed(frame::FailureReason::Stopped);
                }
                continue;
            }
            let Some(now) = timestamp.filter(|_| req.buffer.is_alive()) else {
                req.frame.failed(frame::FailureReason::Unknown);
                req.frame.set_dirty(true);
                continue;
            };
            if req.destination.is_some() {
                req.frame.ready(req.update, now);
                continue;
            }
            let parts = pixels.expect("SHM completion requires a readback");
            let destination = req.region();
            let copied = with_buffer_contents_mut(&req.buffer, |dst, _, data| {
                // Shared readbacks can cover several independent cropped requests.
                for &([sx, sy, r, b], ref src) in parts {
                    let (w, h) = (r - sx, b - sy);
                    let source =
                        Region::new((sx as i32, sy as i32).into(), (w as i32, h as i32).into());
                    let Some(region) = source.intersection(destination) else {
                        continue;
                    };
                    let pitch = w as usize * 4;
                    let row = region.size.w as usize * 4;
                    let x = (region.loc.x as usize - sx as usize) * 4;
                    let y = region.loc.y as usize - sy as usize;
                    let offset = region.loc - destination.loc;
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
    binding: SourceBinding,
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
        let Some((source, generation)) = &view.binding else {
            return client.get_data::<super::XWaylandClientData>().is_some();
        };
        match access(&client) {
            Some(Access::Portal) => true,
            Some(Access::Grim) => matches!(source, CaptureSource::Physical(_)),
            Some(Access::View(lease)) => Arc::as_ptr(lease) == generation.as_ptr(),
            None => false,
        }
    }

    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        id: New<WlOutput>,
        view: &Viewport,
        init: &mut DataInit<'_, Self>,
    ) {
        let output = init.init(id, view.clone());
        if view.binding.is_none()
            && let Some(server) = &mut state.x11
        {
            server.output = Some(output.clone());
        }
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
    reexports::wayland_protocols::xdg::xdg_output::zv1::server::{
        zxdg_output_manager_v1::{self as xdg, ZxdgOutputManagerV1 as XdgOutputs},
        zxdg_output_v1::ZxdgOutputV1,
    },
    wayland::output::{OutputUserData, WlOutputData, XdgOutputUserData},
};

// Delegate Smithay's desktop outputs while filtering out private capture clients.
impl GlobalDispatch<WlOutput, WlOutputData> for ProtocolState {
    fn can_view(client: Client, _: &WlOutputData) -> bool {
        access(&client).is_none() && client.get_data::<super::XWaylandClientData>().is_none()
    }
    fn bind(
        state: &mut Self,
        handle: &DisplayHandle,
        client: &Client,
        id: New<WlOutput>,
        data: &WlOutputData,
        init: &mut DataInit<'_, Self>,
    ) {
        smithay::wayland::GlobalDispatch2::bind(data, state, handle, client, id, init);
    }
}
impl super::forward::Forward<OutputUserData> for WlOutput {}
impl super::forward::Forward<super::forward::Bind<smithay::wayland::GlobalData>> for XdgOutputs {}

impl super::forward::Forward<XdgOutputUserData> for ZxdgOutputV1 {}

// Capture clients see upright outputs. Normal desktop
// clients receive the live layout and subsequent changes from Smithay.
impl Dispatch<XdgOutputs, smithay::wayland::GlobalData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &XdgOutputs,
        request: xdg::Request,
        data: &smithay::wayland::GlobalData,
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
            other => smithay::wayland::Dispatch2::request(
                data, state, client, manager, other, handle, init,
            ),
        }
    }
}
smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [ZxdgOutputV1: ()] => super::Ignore);

pub(super) fn x11_output(
    handle: &DisplayHandle,
    output: smithay::output::Output,
) -> super::GlobalId {
    handle.create_global::<ProtocolState, WlOutput, _>(
        4,
        Viewport {
            binding: None,
            output,
        },
    )
}

pub(super) fn desktop_outputs(handle: &DisplayHandle) {
    handle.create_global::<ProtocolState, XdgOutputs, _>(3, smithay::wayland::GlobalData);
}
