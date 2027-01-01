//! One scoped Wayland connection, session and destination per Viewport consumer.
use crate::View;
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    os::fd::{AsFd, OwnedFd},
};
use tokio::io::unix::AsyncFd;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::WlOutput,
        wl_registry::WlRegistry,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols::{
    ext::{
        image_capture_source::v1::client::{
            ext_image_capture_source_v1::ExtImageCaptureSourceV1,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1 as Sources,
        },
        image_copy_capture::v1::client::{
            ext_image_copy_capture_frame_v1 as frame, ext_image_copy_capture_manager_v1 as manager,
            ext_image_copy_capture_session_v1 as session,
        },
    },
    wp::linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1 as Dmabuf,
    },
};

// DMA-BUF uses DRM fourcc identifiers. wl_shm assigns XRGB8888 the value 1.
const DRM_FORMAT_XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

#[derive(Default)]
struct State {
    size: Option<[u32; 2]>,
    device: Option<u64>,
    modifier: Option<u64>,
    stopped: bool,
    frame: Option<frame::ExtImageCopyCaptureFrameV1>,
    valid: bool,
    damage: Option<[u32; 4]>,
    result: Option<Result<()>>,
}
impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore Sources);
delegate_noop!(State: ignore ExtImageCaptureSourceV1);
delegate_noop!(State: ignore manager::ExtImageCopyCaptureManagerV1);
delegate_noop!(State: ignore Dmabuf);
delegate_noop!(State: ignore params::ZwpLinuxBufferParamsV1);

impl Dispatch<session::ExtImageCopyCaptureSessionV1, ()> for State {
    fn event(
        s: &mut Self,
        _: &session::ExtImageCopyCaptureSessionV1,
        e: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            session::Event::BufferSize { width, height } => s.size = Some([width, height]),
            session::Event::DmabufDevice { device } => {
                s.device = device.try_into().ok().map(u64::from_ne_bytes)
            }
            session::Event::DmabufFormat { format, modifiers } if format == DRM_FORMAT_XRGB8888 => {
                s.modifier = modifiers.first_chunk().copied().map(u64::from_ne_bytes);
            }
            session::Event::Stopped => s.stopped = true,
            _ => {}
        }
    }
}
impl Dispatch<frame::ExtImageCopyCaptureFrameV1, ()> for State {
    fn event(
        s: &mut Self,
        frame: &frame::ExtImageCopyCaptureFrameV1,
        e: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if s.frame.as_ref() != Some(frame) {
            return;
        }
        match e {
            frame::Event::Damage {
                x,
                y,
                width,
                height,
            } => {
                // Keep a conservative box. Missing or invalid damage requires a read.
                let rect = if x >= 0 && y >= 0 && width > 0 && height > 0 {
                    [
                        x as u32,
                        y as u32,
                        x as u32 + width as u32,
                        y as u32 + height as u32,
                    ]
                } else {
                    [0, 0, u32::MAX, u32::MAX]
                };
                s.damage = Some(match s.damage {
                    Some([l, t, r, b]) => [
                        l.min(rect[0]),
                        t.min(rect[1]),
                        r.max(rect[2]),
                        b.max(rect[3]),
                    ],
                    None => rect,
                });
            }
            frame::Event::Ready => s.result = Some(Ok(())),
            frame::Event::Failed { reason } => {
                s.result = Some(Err(anyhow::anyhow!("capture failed: {reason:?}")))
            }
            _ => {}
        }
    }
}

pub struct Capture {
    conn: Connection,
    fd: AsyncFd<OwnedFd>,
    queue: wayland_client::EventQueue<State>,
    state: State,
    buffer: WlBuffer,
    session: session::ExtImageCopyCaptureSessionV1,
    extent: [u32; 2],
}

impl Capture {
    pub fn shm(view: View) -> Result<(Self, File)> {
        Self::new(view, false, |globals, qh, _, [w, h]| {
            let size = i32::try_from(u64::from(w) * u64::from(h) * 4)?;
            let file = File::from(nix::sys::memfd::memfd_create(
                c"axial-viewport",
                nix::sys::memfd::MFdFlags::MFD_CLOEXEC,
            )?);
            file.set_len(size as u64)?;
            let shm: WlShm = globals.bind(qh, 1..=1, ())?;
            let pool = shm.create_pool(file.as_fd(), size, qh, ());
            let buffer = pool.create_buffer(
                0,
                w as i32,
                h as i32,
                w as i32 * 4,
                Format::Xrgb8888,
                qh,
                (),
            );
            pool.destroy();
            Ok((buffer, file))
        })
    }

    pub fn dmabuf<T>(
        view: View,
        allocate: impl FnOnce(u64, u64, [u32; 2]) -> Result<(OwnedFd, u32, u32, T)>,
    ) -> Result<(Self, T)> {
        Self::new(view, true, |globals, qh, state, extent| {
            let dmabuf: Dmabuf = globals.bind(qh, 2..=5, ())?;
            let modifier = state.modifier.context("no XRGB8888 DMA-BUF modifier")?;
            let dev = state.device.context("no capture device")?;
            let (fd, offset, stride, resource) = allocate(dev, modifier, extent)?;
            let [width, height] = extent;
            let params = dmabuf.create_params(qh, ());
            params.add(
                fd.as_fd(),
                0,
                offset,
                stride,
                (modifier >> 32) as u32,
                modifier as u32,
            );
            let buffer = params.create_immed(
                width as i32,
                height as i32,
                DRM_FORMAT_XRGB8888,
                params::Flags::empty(),
                qh,
                (),
            );
            params.destroy();
            Ok((buffer, resource))
        })
    }

    fn new<T>(
        view: View,
        cursors: bool,
        allocate: impl FnOnce(
            &GlobalList,
            &QueueHandle<State>,
            &State,
            [u32; 2],
        ) -> Result<(WlBuffer, T)>,
    ) -> Result<(Self, T)> {
        let extent = view.extent;
        view.display.set_nonblocking(true)?;
        let conn = Connection::from_socket(view.display)?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
        let qh = queue.handle();
        let sources: Sources = globals.bind(&qh, 1..=1, ())?;
        let output: WlOutput = globals.bind(&qh, 1..=4, ())?;
        let manager: manager::ExtImageCopyCaptureManagerV1 = globals.bind(&qh, 1..=1, ())?;
        let source = sources.create_source(&output, &qh, ());
        let session = manager.create_session(
            &source,
            if cursors {
                manager::Options::PaintCursors
            } else {
                manager::Options::empty()
            },
            &qh,
            (),
        );
        source.destroy();
        let mut state = State::default();
        queue.roundtrip(&mut state)?;
        ensure!(
            !state.stopped && state.size == Some(extent),
            "viewport disappeared or changed size"
        );
        let (buffer, resource) = allocate(&globals, &qh, &state, extent)?;
        // This descriptor remains owned by the registration until it is dropped.
        let fd = unsafe { AsyncFd::register(conn.as_fd().try_clone_to_owned()?)? };
        Ok((
            Self {
                conn,
                fd,
                queue,
                state,
                buffer,
                session,
                extent,
            },
            resource,
        ))
    }

    /// Request fresh pixels even if the session is idle. A timed-out wait
    /// may still own a frame, which must be destroyed before creating another.
    pub async fn snapshot(&mut self) -> Result<()> {
        if let Some(frame) = self.state.frame.take() {
            frame.destroy();
            self.state.result = None;
        }
        self.state.valid = false;
        self.next().await
    }

    /// Wait for a frame that may affect the crop. The destination still
    /// accumulates every frame, including those outside the requested area.
    pub async fn next_in(&mut self, [x, y, w, h]: [u32; 4]) -> Result<()> {
        loop {
            self.next().await?;
            if self.state.damage.is_none_or(|[l, t, r, b]| {
                x < r && y < b && l < x.saturating_add(w) && t < y.saturating_add(h)
            }) {
                return Ok(());
            }
        }
    }

    /// A single destination persists across frames. Cancellation keeps the
    /// request alive so the next wait can consume it without losing a change.
    pub async fn next(&mut self) -> Result<()> {
        if self.state.frame.is_none() {
            self.state.damage = None;
            let frame = self.session.create_frame(&self.queue.handle(), ());
            frame.attach_buffer(&self.buffer);
            if !self.state.valid {
                frame.damage_buffer(0, 0, self.extent[0] as i32, self.extent[1] as i32);
            }
            frame.capture();
            self.state.frame = Some(frame);
        }
        let result = loop {
            if let Some(result) = self.state.result.take() {
                break result;
            }
            self.dispatch().await?;
        };
        self.state
            .frame
            .take()
            .expect("capture completion must refer to a pending Wayland frame")
            .destroy();
        self.state.valid = result.is_ok();
        result
    }

    pub async fn dispatch(&mut self) -> Result<()> {
        self.conn.flush()?;
        loop {
            if self.queue.dispatch_pending(&mut self.state)? > 0 {
                ensure!(
                    !self.state.stopped && self.state.size == Some(self.extent),
                    "viewport stopped or changed size"
                );
                return Ok(());
            }
            let mut ready = self.fd.readable().await?;
            if let Some(read) = self.conn.prepare_read() {
                match read.read() {
                    // libwayland reports an empty dispatch where the Rust backend
                    // returns WouldBlock. Neither is a new frame.
                    Ok(0) => ready.clear_ready(),
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if e.kind() == std::io::ErrorKind::WouldBlock =>
                    {
                        ready.clear_ready()
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
}
