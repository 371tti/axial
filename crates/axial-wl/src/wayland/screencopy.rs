//! The portal consumes the selected viewport's completed BGRA readback via wl_shm.
use super::{ClientState, ProtocolState, WaylandControl};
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
use std::{
    collections::HashMap,
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::Mutex,
    time::Duration,
};

#[derive(Default)]
pub(super) struct Copies {
    pub enabled: bool,
    trace: bool,
    pending: Vec<CopyRequest>,
    submitted: Vec<CopyRequest>,
    pub(super) viewport_globals: HashMap<usize, (super::GlobalId, super::Mode)>,
    sessions: HashMap<CaptureSource, Vec<Session>>,
}

impl Copies {
    pub fn stop_source(&mut self, source: CaptureSource) {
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
    fn capture_mode(&self, source: CaptureSource) -> super::Mode {
        match source {
            CaptureSource::Physical(index) => self.outputs[index].current_mode().unwrap(),
            CaptureSource::Virtual(id) => self.copies.viewport_globals[&id].1,
        }
    }

    fn source_global(&self, source: CaptureSource) -> Option<&super::GlobalId> {
        match source {
            CaptureSource::Physical(id) => self.output_globals[id].as_ref(),
            CaptureSource::Virtual(id) => self
                .copies
                .viewport_globals
                .get(&id)
                .map(|(global, _)| global),
        }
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

struct CopyRequest {
    cursor: bool,
    viewport: CaptureSource,
    frame: Frame,
    buffer: WlBuffer,
}

struct Capture {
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
            let viewport = output
                .data::<Viewport>()
                .map(|v| CaptureSource::Virtual(v.index))
                .or_else(|| {
                    let monitor = smithay::output::Output::from_resource(&output)?;
                    state
                        .outputs
                        .iter()
                        .position(|o| o == &monitor)
                        .map(CaptureSource::Physical)
                });
            init.init(
                source,
                viewport.and_then(|v| state.source_global(v).cloned().map(|g| (v, g))),
            );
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
                let size = state.capture_mode(viewport).size;
                session.buffer_size(size.w as u32, size.h as u32);
                session.shm_format(Format::Xrgb8888);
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
                (
                    data.viewport.clone(),
                    data.cursor,
                    Mutex::new(Attachment::default()),
                ),
            ));
        }
    }
}
impl Dispatch<Frame, (SourceBinding, bool, Mutex<Attachment>)> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &Frame,
        req: frame::Request,
        (viewport, cursor, attachment): &(SourceBinding, bool, Mutex<Attachment>),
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
                let Some((viewport, _)) = viewport
                    .as_ref()
                    .filter(|(v, g)| state.source_global(*v) == Some(g))
                else {
                    frame.failed(frame::FailureReason::Stopped);
                    return;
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
                    viewport: *viewport,
                    cursor: *cursor,
                    frame: frame.clone(),
                    buffer,
                });
            }
            _ => {}
        }
    }
}

impl WaylandControl {
    pub fn enable_screencopy(&mut self) {
        self.state.copies.enabled = true;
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
        if !self.state.copies.enabled {
            return Err(std::io::Error::other("start Axial with --screencopy"));
        }
        if self.clients.len() >= super::MAX_CLIENTS {
            return Err(std::io::Error::other("Wayland client limit reached"));
        }
        let (server, peer) = UnixStream::pair()?;
        let data = ClientState {
            capture: Access::Screenshot.into(),
            ..Default::default()
        };
        let client = self
            .state
            .display
            .insert_client(server, std::sync::Arc::new(data))?;
        self.clients.push_back(client.id());
        Ok(peer.into())
    }

    pub fn screencopy_cursor(&self, viewport: CaptureSource) -> Option<bool> {
        self.state
            .copies
            .pending
            .iter()
            .find(|r| r.viewport == viewport && r.frame.is_alive())
            .map(|r| r.cursor)
    }

    pub fn begin_screencopy(&mut self, viewport: CaptureSource, cursor: bool) -> bool {
        let copies = &mut self.state.copies;
        let before = copies.submitted.len();
        for req in copies
            .pending
            .extract_if(.., |r| r.viewport == viewport && r.cursor == cursor)
        {
            if req.frame.is_alive() {
                copies.submitted.push(req);
            }
        }
        copies.submitted.len() > before
    }

    pub fn finish_screencopy(&mut self, output: usize, pixels: Option<&[u8]>, now: Duration) {
        let physical = self.state.outputs[output].current_mode().unwrap().size;
        let modes = &self.state.copies.viewport_globals;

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
            let size = match viewport {
                CaptureSource::Physical(_) => physical,
                CaptureSource::Virtual(id) => modes[&id].1.size,
            };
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
            frame.transform(wl_output::Transform::Normal);
            frame.damage(0, 0, width, height);
            if self.state.copies.trace {
                eprintln!(
                    "axial: screencopy ready viewport={:?} timestamp_ns={}",
                    viewport,
                    now.as_nanos()
                );
            }
            frame.presentation_time(
                (now.as_secs() >> 32) as u32,
                now.as_secs() as u32,
                now.subsec_nanos(),
            );
            frame.ready();
        }
    }
}

// Portal-only output globals name virtual capture sources independently of
// the regular wl_output globals used by layer-shell surfaces.
#[derive(Clone)]
pub(super) struct Viewport {
    pub index: usize,
    pub name: String,
}

fn portal(client: &Client) -> bool {
    client
        .get_data::<ClientState>()
        .and_then(|s| s.capture.get())
        == Some(&Access::Portal)
}

#[derive(PartialEq, Debug)]
pub(super) enum Access {
    Portal,
    Screenshot,
}

impl GlobalDispatch<WlOutput, Viewport> for ProtocolState {
    fn can_view(client: Client, _: &Viewport) -> bool {
        portal(&client)
    }

    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<WlOutput>,
        view: &Viewport,
        init: &mut DataInit<'_, Self>,
    ) {
        let output = init.init(id, view.clone());
        let mode = state.capture_mode(CaptureSource::Virtual(view.index));
        output.geometry(
            0,
            0,
            0,
            0,
            wl_output::Subpixel::Unknown,
            "Axial".into(),
            view.name.clone(),
            wl_output::Transform::Normal,
        );
        output.mode(
            wl_output::Mode::Current | wl_output::Mode::Preferred,
            mode.size.w,
            mode.size.h,
            mode.refresh,
        );
        if output.version() >= 4 {
            output.name(format!("Axial-view-{}", view.name));
            output.description(format!("Viewport {}", view.name));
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

use smithay::reexports::wayland_protocols::xdg::xdg_output::zv1::server::zxdg_output_manager_v1::ZxdgOutputManagerV1 as XdgOutputs;

// Only actual desktop outputs have Smithay xdg-output state. The portal uses
// the names and dimensions from wl_output v4 directly.
pub(super) struct DesktopOnly;
impl GlobalDispatch<XdgOutputs, DesktopOnly> for ProtocolState {
    fn can_view(client: Client, _: &DesktopOnly) -> bool {
        !portal(&client)
    }
    fn bind(
        state: &mut Self,
        handle: &DisplayHandle,
        client: &Client,
        id: New<XdgOutputs>,
        _: &DesktopOnly,
        init: &mut DataInit<'_, Self>,
    ) {
        <Self as GlobalDispatch<XdgOutputs, ()>>::bind(state, handle, client, id, &(), init);
    }
}

pub(super) fn desktop_outputs(handle: &DisplayHandle) {
    handle.create_global::<ProtocolState, XdgOutputs, _>(3, DesktopOnly);
}
