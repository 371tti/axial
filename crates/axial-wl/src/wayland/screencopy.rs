//! The portal consumes the primary output's completed BGRA readback via wl_shm.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use super::{ClientState, ProtocolState, WaylandControl};
use smithay::{
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self as frame, ZwlrScreencopyFrameV1 as Frame},
            zwlr_screencopy_manager_v1::{self as manager, ZwlrScreencopyManagerV1 as Manager},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            protocol::{wl_buffer::WlBuffer, wl_shm::Format},
        },
    },
    wayland::shm::with_buffer_contents_mut,
};

#[derive(Default)]
pub(super) struct Copies {
    pub enabled: bool,
    generation: u64,
    pending: Vec<CopyRequest>,
    submitted: Vec<CopyRequest>,
}

struct CopyRequest {
    frame: Frame,
    buffer: WlBuffer,
    damage: bool,
}

struct Region {
    last_copy: Arc<AtomicU64>,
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
    client
        .get_data::<ClientState>()
        .unwrap()
        .portal
        .set(portal)
        .unwrap();
}

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn can_view(client: Client, _: &()) -> bool {
        client
            .get_data::<ClientState>()
            .and_then(|state| state.portal.get())
            == Some(&true)
    }

    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, Arc::new(AtomicU64::new(u64::MAX)));
    }
}

impl Dispatch<Manager, Arc<AtomicU64>> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Manager,
        request: manager::Request,
        last_copy: &Arc<AtomicU64>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let (w, h) = state.output_size;
        // Axial exposes one scale-1 output. Its software cursor is part of scanout.
        let (id, x, y, width, height) = match request {
            manager::Request::CaptureOutput { frame, .. } => (frame, 0, 0, w, h),
            manager::Request::CaptureOutputRegion {
                frame,
                x,
                y,
                width,
                height,
                ..
            } => (frame, x, y, width, height),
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
                last_copy: last_copy.clone(),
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
        state.copies.pending.push(CopyRequest {
            frame: frame.clone(),
            buffer,
            damage,
        });
    }
}

impl WaylandControl {
    pub fn enable_screencopy(&mut self) {
        self.state.copies.enabled = true;
        self.state
            .display
            .create_global::<ProtocolState, Manager, _>(3, ());
    }

    pub fn screencopy_pending(&self) -> bool {
        let copies = &self.state.copies;
        copies.pending.iter().any(|req| {
            !req.damage
                || req
                    .frame
                    .data::<Region>()
                    .unwrap()
                    .last_copy
                    .load(Ordering::Relaxed)
                    != copies.generation
        })
    }

    pub fn begin_screencopy(&mut self) -> bool {
        let copies = &mut self.state.copies;
        copies.generation = copies.generation.wrapping_add(1);
        std::mem::swap(&mut copies.submitted, &mut copies.pending);
        !copies.submitted.is_empty()
    }

    pub fn finish_screencopy(&mut self, pixels: Option<&[u8]>, now: Duration) {
        let stride = self.state.output_size.0 as usize * 4;

        for CopyRequest {
            frame,
            buffer,
            damage,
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
            r.last_copy
                .store(self.state.copies.generation, Ordering::Relaxed);
            frame.flags(frame::Flags::empty());
            if damage {
                frame.damage(0, 0, r.width as u32, r.height as u32);
            }
            frame.ready(
                (now.as_secs() >> 32) as u32,
                now.as_secs() as u32,
                now.subsec_nanos(),
            );
        }
    }
}
