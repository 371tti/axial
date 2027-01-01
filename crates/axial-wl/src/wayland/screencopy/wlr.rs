//! Version 1 offers a single, tightly packed SHM buffer per frame.
use super::{CaptureSource, CopyFrame, CopyRequest, ProtocolState, Region, full_region};
use smithay::reexports::{
    wayland_protocols_wlr::screencopy::v1::server::{
        zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as manager,
    },
    wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, Resource, protocol::wl_shm::Format,
    },
};
use std::sync::{Mutex, Weak};

pub(super) use frame::ZwlrScreencopyFrameV1 as Frame;
pub(super) use manager::ZwlrScreencopyManagerV1 as Manager;

struct Offer {
    viewport: CaptureSource,
    generation: Weak<()>,
    cursor: bool,
    region: Region,
}

fn clip(size: [u32; 2], region: Option<[i32; 4]>) -> Option<Region> {
    // Capture outputs have scale 1 and normal transform.
    let bounds = full_region(size);
    let Some([x, y, w, h]) = region else {
        return Some(bounds);
    };
    if w <= 0 || h <= 0 {
        return None;
    }
    bounds.intersection(Region::new((x, y).into(), (w, h).into()))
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
        let (frame, cursor, output, region) = match request {
            manager::Request::CaptureOutput {
                frame,
                overlay_cursor,
                output,
            } => (frame, overlay_cursor, output, None),
            manager::Request::CaptureOutputRegion {
                frame,
                overlay_cursor,
                output,
                x,
                y,
                width,
                height,
            } => (frame, overlay_cursor, output, Some([x, y, width, height])),
            _ => return,
        };
        let offer = state
            .output_source(&output)
            .and_then(|(viewport, generation)| {
                let region = clip(state.copies.targets[&viewport].size, region)?;
                // A wl_shm_pool size is a signed 32-bit byte count.
                region.size.w.checked_mul(region.size.h)?.checked_mul(4)?;
                Some(Offer {
                    viewport,
                    generation,
                    cursor: cursor != 0,
                    region,
                })
            });
        let size = offer.as_ref().map(|o| o.region.size);
        let frame = init.init(frame, Mutex::new(offer));
        if let Some(size) = size {
            frame.buffer(
                Format::Xrgb8888,
                size.w as u32,
                size.h as u32,
                size.w as u32 * 4,
            );
        } else {
            frame.failed();
        }
    }
}

impl Dispatch<Frame, Mutex<Option<Offer>>> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &Frame,
        request: frame::Request,
        offer: &Mutex<Option<Offer>>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let frame::Request::Copy { buffer } = request else {
            return;
        };
        let Some(offer) = offer
            .lock()
            .expect("wlr screencopy offer lock poisoned while consuming a frame")
            .take()
        else {
            frame.post_error(frame::Error::AlreadyUsed, "frame already used");
            return;
        };
        if !state.current_source(offer.viewport, &offer.generation) {
            frame.failed();
            return;
        }
        state.copies.enqueue(CopyRequest {
            update: Default::default(),
            viewport: offer.viewport,
            generation: offer.generation,
            cursor: offer.cursor,
            size: state.copies.targets[&offer.viewport].size,
            frame: std::rc::Rc::new(CopyFrame::Wlr(frame.clone(), offer.region)),
            buffer,
            destination: None,
        });
    }
}

pub(super) fn invalid_buffer(frame: &Frame) {
    frame.post_error(
        frame::Error::InvalidBuffer,
        "expected the advertised SHM buffer",
    );
}

pub(super) fn ready(frame: &Frame, hi: u32, lo: u32, nsec: u32) {
    frame.flags(frame::Flags::empty());
    frame.ready(hi, lo, nsec);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_clip_to_logical_output_even_when_endpoints_overflow() {
        let output = [12, 9];
        assert_eq!(
            clip(output, Some([-3, 4, 10, i32::MAX])),
            Some(Region::new((0, 4).into(), (7, 5).into()))
        );
        assert_eq!(clip(output, Some([12, 0, i32::MAX, 2])), None);
        assert_eq!(clip(output, Some([1, 1, -1, 3])), None);
    }
}
