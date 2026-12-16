//! A single scoped connection exposes exactly one output. Only request the
//! next capture after the encoder has relinquished its DMA-BUF.
use crate::desktop::View;
use anyhow::{Context, Result, bail, ensure};
use axial_rd_video::Encoder;
use gbm::{Device, Format, Modifier};
use std::{
    fs,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::MetadataExt,
    },
};
use tokio::io::unix::AsyncFd;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_buffer::WlBuffer, wl_output::WlOutput, wl_registry::WlRegistry},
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
#[derive(Default)]
struct State {
    size: Option<[u32; 2]>,
    device: Option<u64>,
    modifier: Option<u64>,
    stopped: bool,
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
            session::Event::DmabufFormat { format, modifiers }
                if format == Format::Xrgb8888 as u32 =>
            {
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
        _: &frame::ExtImageCopyCaptureFrameV1,
        e: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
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
    pub fn new(view: View) -> Result<(Self, Encoder)> {
        let extent = view.extent;
        view.display.set_nonblocking(true)?;
        let conn = Connection::from_socket(view.display)?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
        let qh = queue.handle();
        let sources: Sources = globals.bind(&qh, 1..=1, ())?;
        let output: WlOutput = globals.bind(&qh, 1..=4, ())?;
        let manager: manager::ExtImageCopyCaptureManagerV1 = globals.bind(&qh, 1..=1, ())?;
        let dmabuf: Dmabuf = globals.bind(&qh, 2..=5, ())?;
        let source = sources.create_source(&output, &qh, ());
        let session = manager.create_session(&source, manager::Options::PaintCursors, &qh, ());
        source.destroy();
        let mut state = State::default();
        queue.roundtrip(&mut state)?;
        ensure!(
            !state.stopped && state.size == Some(extent),
            "viewport disappeared or changed size"
        );
        let modifier = state.modifier.context("no XRGB8888 DMA-BUF modifier")?;
        let dev = state.device.context("no capture device")?;
        let node = fs::read_dir("/dev/dri")?
            .filter_map(Result::ok)
            .find(|e| {
                e.file_name().as_encoded_bytes().starts_with(b"renderD")
                    && e.metadata().is_ok_and(|m| m.rdev() == dev)
            })
            .context("missing render node")?;
        let gbm = Device::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(node.path())?,
        )?;
        let [width, height] = extent;
        let bo = gbm.create_buffer_object_with_modifiers::<()>(
            width,
            height,
            Format::Xrgb8888,
            [Modifier::from(modifier)].into_iter(),
        )?;
        let fd = bo.fd()?;
        let params = dmabuf.create_params(&qh, ());
        params.add(
            fd.as_fd(),
            0,
            bo.offset(0),
            bo.stride(),
            (modifier >> 32) as u32,
            modifier as u32,
        );
        let buffer = params.create_immed(
            width as i32,
            height as i32,
            Format::Xrgb8888 as u32,
            params::Flags::empty(),
            &qh,
            (),
        );
        params.destroy();
        let node = (
            nix::sys::stat::major(dev) as i64,
            nix::sys::stat::minor(dev) as i64,
        );
        let encoder = Encoder::new(extent, node, fd, bo.stride(), bo.offset(0), modifier)?;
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
            encoder,
        ))
    }

    pub async fn next(&mut self) -> Result<()> {
        let frame = self.session.create_frame(&self.queue.handle(), ());
        frame.attach_buffer(&self.buffer);
        frame.damage_buffer(0, 0, self.extent[0] as i32, self.extent[1] as i32);
        frame.capture();
        loop {
            self.conn.flush()?;
            self.queue.dispatch_pending(&mut self.state)?;
            if self.state.stopped || self.state.size != Some(self.extent) {
                bail!("viewport disappeared or changed size");
            }
            if let Some(result) = self.state.result.take() {
                frame.destroy();
                return result;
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
