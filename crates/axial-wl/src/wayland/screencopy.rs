//! Authorized viewport capture into client-supplied SHM or DMA-BUF storage.
use super::{ClientState, DmabufContent, ProtocolState, WaylandControl};
use smithay::backend::allocator::{Buffer, Fourcc};
use smithay::{
    reexports::{
        wayland_protocols::ext::{
            image_capture_source::v1::server::{
                ext_image_capture_source_v1::{self as source, ExtImageCaptureSourceV1 as Source},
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
    wayland::shm::with_buffer_contents_mut,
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
    suspended: bool,
    pub portal: bool,
    trace: bool,
    pending: Vec<CopyRequest>,
    submitted: Vec<CopyRequest>,
    gpu: Option<CopyRequest>,
    modifiers: Vec<u64>,
    device: Option<libc::dev_t>,
    outputs: HashMap<CaptureSource, CaptureOutput>,
    sessions: HashMap<CaptureSource, Vec<Session>>,
}

struct CaptureOutput {
    global: super::GlobalId,
    output: smithay::output::Output,
    viewers: Arc<()>,
}

impl Copies {
    pub fn publish(
        &mut self,
        display: &DisplayHandle,
        source: CaptureSource,
        output: &smithay::output::Output,
    ) {
        if self.enabled && !self.suspended {
            let view = Viewport {
                source,
                output: output.clone(),
            };
            let global = display.create_global::<ProtocolState, WlOutput, _>(4, view);
            self.outputs.insert(
                source,
                CaptureOutput {
                    global,
                    output: output.clone(),
                    viewers: Arc::new(()),
                },
            );
        }
    }

    pub fn stop_source(&mut self, display: &DisplayHandle, source: CaptureSource) {
        if let Some(output) = self.outputs.remove(&source) {
            display.remove_global::<ProtocolState>(output.global);
        }
        if let Some(sessions) = self.sessions.remove(&source) {
            for session in sessions.into_iter().filter(|session| session.is_alive()) {
                session.stopped();
            }
        }
        for requests in [&mut self.pending, &mut self.submitted] {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptureSource {
    Physical(usize),
    Virtual(usize),
}

type SourceBinding = Option<(CaptureSource, super::GlobalId)>;

impl ProtocolState {
    pub(super) fn suspend_captures(&mut self) {
        self.copies.suspended = true;
        for source in self.copies.outputs.keys().copied().collect::<Vec<_>>() {
            self.copies.stop_source(&self.display, source);
        }
    }

    pub(super) fn resume_captures(&mut self) {
        self.copies.suspended = false;
        for (i, o) in self.outputs.iter().enumerate() {
            if self.output_globals[i].is_some() {
                self.copies
                    .publish(&self.display, CaptureSource::Physical(i), o);
            }
        }
        for (&id, (o, _)) in &self.viewport_outputs {
            self.copies
                .publish(&self.display, CaptureSource::Virtual(id), o);
        }
    }

    fn source_global(&self, source: CaptureSource) -> Option<&super::GlobalId> {
        if self.lock.is_some() {
            return None;
        }
        self.copies.outputs.get(&source).map(|o| &o.global)
    }
}

impl CaptureSource {
    fn output(self) -> usize {
        match self {
            Self::Physical(i) => i,
            Self::Virtual(_) => 0,
        }
    }
}

struct FrameData {
    viewport: SourceBinding,
    cursor: bool,
    dirty: Arc<AtomicBool>,
    attachment: Mutex<Attachment>,
}

struct CopyRequest {
    dirty: Arc<AtomicBool>,
    cursor: bool,
    viewport: CaptureSource,
    frame: Frame,
    buffer: WlBuffer,
    destination: Option<Arc<DmabufContent>>,
    global: super::GlobalId,
}

impl CopyRequest {
    fn needs_gpu_copy(&self, source: CaptureSource) -> bool {
        self.viewport == source
            && self.destination.is_some()
            && self.frame.is_alive()
            && self.dirty.load(Relaxed)
    }
}

struct Capture {
    dirty: Arc<AtomicBool>,
    cursor: bool,
    viewport: SourceBinding,
    current: Mutex<Option<Frame>>,
}
#[derive(Default)]
struct Attachment {
    buffer: Option<WlBuffer>,
    captured: bool,
}

pub(super) fn identify(client: &Client, display: &DisplayHandle) {
    let portal = client
        .get_credentials(display)
        .ok()
        .and_then(|cred| std::fs::read_link(format!("/proc/{}/exe", cred.pid)).ok())
        .is_some_and(|exe| exe == std::path::Path::new("/usr/lib/xdg-desktop-portal-wlr"));
    if portal {
        client
            .get_data::<ClientState>()
            .unwrap()
            .capture
            .set(Access::Portal)
            .unwrap();
    }
}

macro_rules! capture_global {
    ($ty:ty) => {
        impl GlobalDispatch<$ty, ()> for ProtocolState {
            fn can_view(client: Client, _: &()) -> bool {
                client
                    .get_data::<ClientState>()
                    .and_then(|s| s.capture.get())
                    .is_some()
            }
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                id: New<$ty>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                init.init(id, ());
            }
        }
    };
}
capture_global!(Outputs);
capture_global!(Manager);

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
            let binding = output.data::<Viewport>().and_then(|v| {
                let current = state.copies.outputs.get(&v.source)?;
                (current.output == v.output).then(|| (v.source, current.global.clone()))
            });
            init.init(source, binding);
        }
    }
}
impl Dispatch<Source, SourceBinding> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &Source,
        _: source::Request,
        _: &SourceBinding,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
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
                let viewport = source.data::<SourceBinding>().unwrap().clone();
                let session = init.init(
                    session,
                    Capture {
                        cursor: options.contains(manager::Options::PaintCursors),
                        viewport: viewport.clone(),
                        current: Mutex::default(),
                        dirty: Arc::new(AtomicBool::new(true)),
                    },
                );
                let Some((viewport, _)) =
                    viewport.filter(|(v, g)| state.source_global(*v) == Some(g))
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
                let size = state.copies.outputs[&viewport]
                    .output
                    .current_mode()
                    .unwrap()
                    .size;
                session.buffer_size(size.w as u32, size.h as u32);
                session.shm_format(Format::Xrgb8888);
                if !state.copies.modifiers.is_empty() {
                    if let Some(device) = state.copies.device {
                        session.dmabuf_device(device.to_ne_bytes().to_vec());
                    }
                    let modifiers = state
                        .copies
                        .modifiers
                        .iter()
                        .flat_map(|m| m.to_ne_bytes())
                        .collect();
                    session.dmabuf_format(Fourcc::Xrgb8888 as u32, modifiers);
                }
                session.done();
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
                    dirty: Arc::new(AtomicBool::new(true)),
                },
            );
            if std::mem::replace(&mut *used.lock().unwrap(), true) {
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
            let mut current = data.current.lock().unwrap();
            if current.as_ref().is_some_and(Resource::is_alive) {
                session.post_error(session::Error::DuplicateFrame, "previous frame still alive");
                return;
            }
            *current = Some(init.init(
                frame,
                FrameData {
                    viewport: data.viewport.clone(),
                    cursor: data.cursor,
                    dirty: data.dirty.clone(),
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
            dirty,
            attachment,
        }: &FrameData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let mut data = attachment.lock().unwrap();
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
            frame::Request::Capture => {
                data.captured = true;
                let Some(buffer) = data.buffer.take() else {
                    frame.post_error(frame::Error::NoBuffer, "missing buffer");
                    return;
                };
                let Some((viewport, global)) = viewport
                    .as_ref()
                    .filter(|(v, g)| state.source_global(*v) == Some(g))
                else {
                    frame.failed(frame::FailureReason::Stopped);
                    return;
                };
                let destination = if let Ok(dma) = smithay::wayland::dmabuf::get_dmabuf(&buffer) {
                    let format = dma.format();
                    let size = state.copies.outputs[viewport]
                        .output
                        .current_mode()
                        .unwrap()
                        .size;
                    if format.code != Fourcc::Xrgb8888
                        || !state.copies.modifiers.contains(&format.modifier.into())
                        || dma.size().w != size.w
                        || dma.size().h != size.h
                    {
                        frame.failed(frame::FailureReason::BufferConstraints);
                        return;
                    }
                    Some(state.dmabuf_leases.attach(buffer.clone(), dma.clone()))
                } else {
                    None
                };
                let pending = &mut state.copies.pending;
                pending.retain(|r| r.frame.is_alive());
                if pending.len() >= 8 {
                    frame.failed(frame::FailureReason::Unknown);
                    return;
                }
                if state.copies.trace {
                    eprintln!("axial: screencopy request viewport={viewport:?}");
                }
                pending.push(CopyRequest {
                    dirty: dirty.clone(),
                    viewport: *viewport,
                    cursor: *cursor,
                    frame: frame.clone(),
                    buffer,
                    destination,
                    global: global.clone(),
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
    }

    pub fn screenshot_socket(&mut self) -> std::io::Result<OwnedFd> {
        self.viewport_socket(CaptureSource::Physical(0))
            .map(|(fd, _)| fd)
    }

    pub fn viewport_socket(&mut self, source: CaptureSource) -> std::io::Result<(OwnedFd, String)> {
        let target = self
            .state
            .copies
            .outputs
            .get(&source)
            .ok_or_else(|| std::io::Error::other("viewport unavailable or capture disabled"))?;
        let name = target.output.name();
        let access = Access::View {
            output: target.output.clone(),
            _lease: target.viewers.clone(),
        };
        Ok((self.capture_socket(access)?, name))
    }

    pub fn capture_in_use(&self, source: CaptureSource) -> bool {
        let copies = &self.state.copies;
        copies
            .outputs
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

    pub fn damage_captures(&self, source: Option<CaptureSource>) {
        for (id, sessions) in &self.state.copies.sessions {
            if source.is_none_or(|s| s == *id) {
                for session in sessions {
                    session
                        .data::<Capture>()
                        .unwrap()
                        .dirty
                        .store(true, Relaxed);
                }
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

    pub fn gpu_copy_pending(&self, source: CaptureSource) -> bool {
        self.state
            .copies
            .pending
            .iter()
            .any(|r| r.needs_gpu_copy(source))
    }

    pub fn begin_gpu_copy(&mut self, source: CaptureSource) -> Option<(bool, Arc<DmabufContent>)> {
        let copies = &mut self.state.copies;
        let index = copies
            .pending
            .iter()
            .position(|r| r.needs_gpu_copy(source))?;
        let req = copies.pending.remove(index);
        // Consume damage at submission. Changes while the GPU is busy remain pending.
        req.dirty.store(false, Relaxed);
        let destination = req.destination.as_ref().unwrap().clone();
        let cursor = req.cursor;
        copies.gpu = Some(req);
        Some((cursor, destination))
    }

    pub fn finish_gpu_copy(&mut self, timestamp: Option<Duration>) {
        let Some(req) = self.state.copies.gpu.take() else {
            return;
        };
        if !req.frame.is_alive() {
            req.dirty.store(true, Relaxed);
            return;
        }
        if self.state.source_global(req.viewport) != Some(&req.global) {
            req.frame.failed(frame::FailureReason::Stopped);
        } else if let Some(now) = timestamp.filter(|_| req.buffer.is_alive()) {
            let [w, h] = req.destination.unwrap().size();
            ready(req.frame, w as i32, h as i32, now);
        } else {
            req.dirty.store(true, Relaxed);
            req.frame.failed(frame::FailureReason::Unknown);
        }
    }

    pub fn screencopy_cursor(&self, viewport: CaptureSource) -> Option<bool> {
        self.state
            .copies
            .pending
            .iter()
            .find(|r| r.viewport == viewport && r.destination.is_none() && r.frame.is_alive())
            .map(|r| r.cursor)
    }

    pub fn begin_screencopy(&mut self, viewport: CaptureSource, cursor: bool) -> bool {
        let copies = &mut self.state.copies;
        let before = copies.submitted.len();
        for req in copies.pending.extract_if(.., |r| {
            r.viewport == viewport && r.destination.is_none() && r.cursor == cursor
        }) {
            if req.frame.is_alive() {
                copies.submitted.push(req);
            }
        }
        copies.submitted.len() > before
    }

    pub fn finish_screencopy(&mut self, output: usize, pixels: Option<&[u8]>, now: Duration) {
        let outputs = &self.state.copies.outputs;

        for CopyRequest {
            frame,
            buffer,
            viewport,
            ..
        } in self
            .state
            .copies
            .submitted
            .extract_if(.., |r| r.viewport.output() == output)
        {
            if !frame.is_alive() {
                continue;
            }
            let size = outputs[&viewport].output.current_mode().unwrap().size;
            let (width, height) = (size.w, size.h);
            let row = width as usize * 4;
            let Some(src) =
                pixels.filter(|src| buffer.is_alive() && src.len() == row * height as usize)
            else {
                frame.failed(frame::FailureReason::Unknown);
                continue;
            };
            let copied = with_buffer_contents_mut(&buffer, |dst, len, data| {
                let offset = data.offset as usize;
                let stride = data.stride as usize;
                if data.format != Format::Xrgb8888
                    || data.width != width
                    || data.height != height
                    || stride < row
                    || offset > len
                    || (height as usize - 1) * stride + row > len - offset
                {
                    return false;
                }
                for (y, line) in src.chunks_exact(row).take(height as usize).enumerate() {
                    // SAFETY: validated SHM extent. The GPU readback is private.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            line.as_ptr(),
                            dst.add(offset + y * stride),
                            row,
                        );
                    }
                }
                true
            });
            if !matches!(copied, Ok(true)) {
                frame.failed(frame::FailureReason::BufferConstraints);
                continue;
            }
            if self.state.copies.trace {
                eprintln!(
                    "axial: screencopy ready viewport={:?} timestamp_ns={}",
                    viewport,
                    now.as_nanos()
                );
            }
            ready(frame, width, height, now);
        }
    }
}

fn ready(frame: Frame, width: i32, height: i32, now: Duration) {
    frame.transform(wl_output::Transform::Normal);
    frame.damage(0, 0, width, height);
    frame.presentation_time(
        (now.as_secs() >> 32) as u32,
        now.as_secs() as u32,
        now.subsec_nanos(),
    );
    frame.ready();
}

// Capture clients see only the permitted outputs, independent of the desktop layout.
#[derive(Clone)]
struct Viewport {
    source: CaptureSource,
    output: smithay::output::Output,
}

pub(super) fn access(client: &Client) -> Option<&Access> {
    client.get_data::<ClientState>()?.capture.get()
}

#[derive(Debug)]
pub(super) enum Access {
    Portal,
    View {
        output: smithay::output::Output,
        _lease: Arc<()>,
    },
}

impl GlobalDispatch<WlOutput, Viewport> for ProtocolState {
    fn can_view(client: Client, view: &Viewport) -> bool {
        match access(&client) {
            Some(Access::Portal) => true,
            Some(Access::View { output, .. }) => *output == view.output,
            None => false,
        }
    }

    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<WlOutput>,
        view: &Viewport,
        init: &mut DataInit<'_, Self>,
    ) {
        let output = init.init(id, view.clone());
        let mode = view.output.current_mode().unwrap();
        output.geometry(
            0,
            0,
            0,
            0,
            wl_output::Subpixel::Unknown,
            "Axial".into(),
            view.output.name(),
            wl_output::Transform::Normal,
        );
        output.mode(
            wl_output::Mode::Current | wl_output::Mode::Preferred,
            mode.size.w,
            mode.size.h,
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

impl Dispatch<WlOutput, Viewport> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlOutput,
        _: wl_output::Request,
        _: &Viewport,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

use smithay::{
    reexports::{
        wayland_protocols::xdg::xdg_output::zv1::server::{
            zxdg_output_manager_v1::{self as xdg, ZxdgOutputManagerV1 as XdgOutputs},
            zxdg_output_v1::{self, ZxdgOutputV1},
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

// Capture clients see an upright output at the origin. Normal desktop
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
                let view = &output.data::<Viewport>().unwrap().output;
                let xdg = init.init(id, ());
                let size = view.current_mode().unwrap().size;
                xdg.logical_position(0, 0);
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
impl Dispatch<ZxdgOutputV1, ()> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZxdgOutputV1,
        _: zxdg_output_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

pub(super) fn desktop_outputs(handle: &DisplayHandle) {
    handle.create_global::<ProtocolState, XdgOutputs, _>(3, ());
}
