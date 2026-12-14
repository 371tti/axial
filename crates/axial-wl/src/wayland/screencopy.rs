//! The portal consumes the selected viewport's completed BGRA readback via wl_shm.
use super::{ClientState, ProtocolState, WaylandControl};
use smithay::{
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self as frame, ZwlrScreencopyFrameV1 as Frame},
            zwlr_screencopy_manager_v1::{self as manager, ZwlrScreencopyManagerV1 as Manager},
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
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Copies {
    pub enabled: bool,
    trace: bool,
    pending: Vec<CopyRequest>,
    submitted: Vec<CopyRequest>,
}

struct CopyRequest {
    viewport: usize,
    frame: Frame,
    buffer: WlBuffer,
    damage: bool,
}

struct Region {
    viewport: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    used: AtomicBool,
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

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn can_view(client: Client, _: &()) -> bool {
        client
            .get_data::<ClientState>()
            .and_then(|state| state.capture.get())
            .is_some()
    }

    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, ());
    }
}

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Manager,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let (w, h) = state.output_size;
        // Each viewport is scale 1 and includes its composited software cursor.
        let (id, output, x, y, width, height) = match request {
            manager::Request::CaptureOutput { frame, output, .. } => (frame, output, 0, 0, w, h),
            manager::Request::CaptureOutputRegion {
                frame,
                output,
                x,
                y,
                width,
                height,
                ..
            } => (frame, output, x, y, width, height),
            _ => return,
        };
        let right = x.saturating_add(width).min(w);
        let bottom = y.saturating_add(height).min(h);
        let (x, y) = (x.max(0), y.max(0));
        let width = right.saturating_sub(x).max(0) as u32;
        let height = bottom.saturating_sub(y).max(0) as u32;
        let frame = init.init(
            id,
            Region {
                viewport: output.data::<Viewport>().map_or(0, |v| v.index),
                x: x as usize,
                y: y as usize,
                width: width as usize,
                height: height as usize,
                used: AtomicBool::new(false),
            },
        );
        if width == 0 || height == 0 {
            frame.failed();
            return;
        }
        frame.buffer(Format::Xrgb8888, width, height, width * 4);
        if frame.version() >= 3 {
            frame.buffer_done();
        }
    }
}

impl Dispatch<Frame, Region> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &Frame,
        request: frame::Request,
        region: &Region,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let (buffer, damage) = match request {
            frame::Request::Copy { buffer } => (buffer, false),
            frame::Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        if region.used.swap(true, Ordering::Relaxed) {
            frame.post_error(frame::Error::AlreadyUsed, "frame already copied");
            return;
        }
        if region.width == 0 || region.height == 0 {
            return;
        }
        state.copies.pending.retain(|req| req.frame.is_alive());
        if state.copies.pending.len() >= 8 {
            frame.failed();
            return;
        }
        if state.copies.trace {
            eprintln!(
                "axial: screencopy request viewport={} damage={damage}",
                region.viewport
            );
        }
        state.copies.pending.push(CopyRequest {
            viewport: region.viewport,
            frame: frame.clone(),
            buffer,
            damage,
        });
    }
}

impl WaylandControl {
    pub fn enable_screencopy(&mut self) {
        self.state.copies.enabled = true;
        self.state.copies.trace =
            std::env::var_os("AXIAL_CAPTURE_TRACE").as_deref() == Some("1".as_ref());
        self.state
            .display
            .create_global::<ProtocolState, Manager, _>(3, ());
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

    pub fn screencopy_pending(&self, viewport: usize) -> bool {
        self.state
            .copies
            .pending
            .iter()
            .any(|r| r.viewport == viewport && r.frame.is_alive())
    }

    pub fn begin_screencopy(&mut self, viewport: usize) -> bool {
        let copies = &mut self.state.copies;
        for req in copies.pending.extract_if(.., |r| r.viewport == viewport) {
            if req.frame.is_alive() {
                copies.submitted.push(req);
            }
        }
        !copies.submitted.is_empty()
    }

    pub fn finish_screencopy(&mut self, pixels: Option<&[u8]>, now: Duration) {
        let stride = self.state.output_size.0 as usize * 4;

        for CopyRequest {
            frame,
            buffer,
            damage,
            ..
        } in self.state.copies.submitted.drain(..)
        {
            if !frame.is_alive() {
                continue;
            }
            let Some(src) = pixels.filter(|_| buffer.is_alive()) else {
                frame.failed();
                continue;
            };
            let r = frame.data::<Region>().unwrap();
            let row = r.width * 4;
            let copied = with_buffer_contents_mut(&buffer, |dst, len, data| {
                let offset = data.offset as usize;
                if data.format != Format::Xrgb8888
                    || data.width as usize != r.width
                    || data.height as usize != r.height
                    || data.stride as usize != row
                    || offset > len
                    || row * r.height > len - offset
                {
                    return false;
                }
                for y in 0..r.height {
                    let start = (r.y + y) * stride + r.x * 4;
                    // SAFETY: checked pool extent and clipped output region. The GPU
                    // readback is private and cannot alias the client's mapping.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            src[start..start + row].as_ptr(),
                            dst.add(offset + y * row),
                            row,
                        );
                    }
                }
                true
            });
            if !matches!(copied, Ok(true)) {
                frame.post_error(
                    frame::Error::InvalidBuffer,
                    "expected advertised XRGB8888 wl_shm buffer",
                );
                continue;
            }
            frame.flags(frame::Flags::empty());
            if damage {
                frame.damage(0, 0, r.width as u32, r.height as u32);
            }
            if self.state.copies.trace {
                eprintln!(
                    "axial: screencopy ready viewport={} timestamp_ns={}",
                    r.viewport,
                    now.as_nanos()
                );
            }
            frame.ready(
                (now.as_secs() >> 32) as u32,
                now.as_secs() as u32,
                now.subsec_nanos(),
            );
        }
    }
}

// These views are capture sources only. Never add them to an application's
// monitor layout or let a shell create extra panels on them.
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
        let mode = state.output.current_mode().unwrap();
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
