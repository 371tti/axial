use std::{
    collections::HashMap,
    os::fd::{AsFd, BorrowedFd},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use smithay::{
    backend::allocator::{Buffer, dmabuf::Dmabuf},
    reexports::wayland_server::{Resource, backend::ObjectId, protocol::wl_buffer::WlBuffer},
};

pub struct DmabufContent {
    pub dmabuf: Dmabuf,
    pub(super) buffer: WlBuffer,
    committed: AtomicBool,
    release: Option<super::syncobj::Point>,
}

impl DmabufContent {
    pub fn explicit_sync(&self) -> bool {
        self.release.is_some()
    }

    pub(super) fn explicit(&self, release: super::syncobj::Point) -> Arc<Self> {
        Arc::new(Self {
            dmabuf: self.dmabuf.clone(),
            buffer: self.buffer.clone(),
            committed: AtomicBool::new(false),
            release: Some(release),
        })
    }

    pub(super) fn size(&self) -> [u32; 2] {
        let size = self.dmabuf.size();
        [size.w as u32, size.h as u32]
    }

    pub(super) fn committed(&self) {
        self.committed.store(true, Ordering::Relaxed);
    }
}

impl AsFd for DmabufContent {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.dmabuf
            .handles()
            .next()
            .expect("dmabuf has a file descriptor")
    }
}

impl Drop for DmabufContent {
    fn drop(&mut self) {
        if let Some(release) = &self.release {
            if let Err(e) = release.signal() {
                super::reject(&self.buffer, &format!("DRM release failed: {e}"));
                eprintln!("axial: DRM release failed: {e}");
            }
        } else if *self.committed.get_mut() && self.buffer.is_alive() {
            self.buffer.release();
        }
    }
}

#[derive(Default)]
pub(super) struct DmabufLeases {
    buffers: HashMap<ObjectId, Weak<DmabufContent>>,
}

impl DmabufLeases {
    pub(super) fn destroyed(&mut self, buffer: &WlBuffer) {
        self.buffers.remove(&buffer.id());
    }

    pub(super) fn attach(&mut self, buffer: WlBuffer, dmabuf: Dmabuf) -> Arc<DmabufContent> {
        let slot = self.buffers.entry(buffer.id()).or_default();
        if let Some(lease) = slot.upgrade() {
            return lease;
        }
        let lease = Arc::new(DmabufContent {
            dmabuf,
            buffer,
            committed: AtomicBool::new(false),
            release: None,
        });
        *slot = Arc::downgrade(&lease);
        lease
    }
}
