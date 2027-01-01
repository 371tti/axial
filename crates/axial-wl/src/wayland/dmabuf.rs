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

use super::{surface::Releases, syncobj::Point};

// Multiple surfaces (and capture destinations) can reference the same wl_buffer.
pub struct DmabufContent {
    pub dmabuf: Dmabuf,
    pub(super) buffer: WlBuffer,
    committed: AtomicBool,
}

impl DmabufContent {
    pub(super) fn size(&self) -> [u32; 2] {
        let size = self.dmabuf.size();
        [size.w as u32, size.h as u32]
    }
}

impl Drop for DmabufContent {
    fn drop(&mut self) {
        if *self.committed.get_mut() && self.buffer.is_alive() {
            self.buffer.release();
        }
    }
}

// Per-commit notifications must not wait for other uses of the same buffer.
pub struct DmabufAttachment {
    pub content: Arc<DmabufContent>,
    pub(super) release: Option<Point>,
    callbacks: Releases,
}

impl DmabufAttachment {
    pub(super) fn new(content: Arc<DmabufContent>) -> Self {
        Self {
            content,
            release: None,
            callbacks: Releases::default(),
        }
    }

    pub(super) fn committed(&mut self, callbacks: Releases) {
        if self.release.is_none() {
            self.content.committed.store(true, Ordering::Relaxed);
        }
        self.callbacks = callbacks;
    }

    pub fn explicit_sync(&self) -> bool {
        self.release.is_some()
    }

    pub fn into_lease(self) -> Arc<dyn AsFd> {
        if self.release.is_some() || !self.callbacks.is_empty() {
            Arc::new(self)
        } else {
            self.content.clone()
        }
    }
}

impl AsFd for DmabufContent {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.dmabuf
            .handles()
            .next()
            .expect("imported DMA-BUF has no first plane descriptor")
    }
}

impl AsFd for DmabufAttachment {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.content.as_fd()
    }
}

impl Drop for DmabufAttachment {
    fn drop(&mut self) {
        if let Some(release) = &self.release
            && let Err(e) = release.signal()
        {
            super::reject(&self.content.buffer, &format!("DRM release failed: {e}"));
            eprintln!("axial: DRM release failed: {e}");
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
        });
        *slot = Arc::downgrade(&lease);
        lease
    }
}
