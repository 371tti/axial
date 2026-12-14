use std::{
    collections::HashMap,
    error::Error,
    mem::MaybeUninit,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use smithay::{
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, Resource,
        backend::ObjectId,
        protocol::{wl_buffer::WlBuffer, wl_shm, wl_shm_pool},
    },
    wayland::{
        buffer::BufferHandler,
        shm::{ShmBufferUserData, ShmHandler, ShmPoolUserData, ShmState, with_buffer_contents},
    },
};

use super::ProtocolState;

const MAX_SHM_BYTES: usize = 64 * 1024 * 1024;
const MAX_PENDING_SHM_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy)]
pub enum ShmFormat {
    Argb8888,
    Xrgb8888,
}

pub struct ShmContent {
    pub width: u32,
    pub height: u32,
    pub format: ShmFormat,
    lease: Arc<Lease>,
}

// A buffer may be attached to multiple surfaces, including synchronized children.
// Smithay caches our lease instead of its per-surface release-on-replacement path.
struct Lease {
    buffer: WlBuffer,
    committed: AtomicBool,
    size: usize,
    pending_bytes: Arc<AtomicUsize>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.pending_bytes.fetch_sub(self.size, Ordering::Relaxed);
        if *self.committed.get_mut() && self.buffer.is_alive() {
            self.buffer.release();
        }
    }
}

#[derive(Default)]
pub(super) struct ShmLeases {
    buffers: HashMap<ObjectId, Weak<Lease>>,
    pending_bytes: Arc<AtomicUsize>,
}

impl ShmLeases {
    pub(super) fn attach(&mut self, buffer: WlBuffer) -> Result<ShmContent, Box<dyn Error>> {
        // Smithay validates creation against this pool and never allows it to shrink.
        let (width, height, format, size) = with_buffer_contents(&buffer, |_, len, data| {
            let width = usize::try_from(data.width).ok()?;
            let height = usize::try_from(data.height).ok()?;
            let stride = usize::try_from(data.stride).ok()?;
            let offset = usize::try_from(data.offset).ok()?;
            let row = width.checked_mul(4)?;
            let size = row.checked_mul(height)?;
            let end = stride
                .checked_mul(height.checked_sub(1)?)?
                .checked_add(row)?
                .checked_add(offset)?;
            (width > 0
                && height > 0
                && stride >= row
                && end <= len
                && size <= MAX_SHM_BYTES)
                .then_some((width as u32, height as u32, data.format, size))
        })?
        .ok_or("invalid SHM buffer dimensions or row layout")?;
        let format = match format {
            wl_shm::Format::Argb8888 => ShmFormat::Argb8888,
            wl_shm::Format::Xrgb8888 => ShmFormat::Xrgb8888,
            _ => return Err("unsupported SHM format".into()),
        };
        let slot = self.buffers.entry(buffer.id()).or_default();
        let lease = match slot.upgrade() {
            Some(lease) => lease,
            None => {
                self.pending_bytes
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                        used.checked_add(size)
                            .filter(|&n| n <= MAX_PENDING_SHM_BYTES)
                    })
                    .map_err(|_| "too much SHM content awaiting copy")?;
                let lease = Arc::new(Lease {
                    buffer,
                    committed: AtomicBool::new(false),
                    size,
                    pending_bytes: self.pending_bytes.clone(),
                });
                *slot = Arc::downgrade(&lease);
                lease
            }
        };
        Ok(ShmContent {
            width,
            height,
            format,
            lease,
        })
    }
}

impl ShmContent {
    pub(super) fn committed(&self) {
        self.lease.committed.store(true, Ordering::Relaxed);
    }

    /// Copy each row directly into tightly packed renderer staging. No client
    /// pointer or reference outlives Smithay’s SIGBUS-protected access.
    pub fn copy_to(self, dest: &mut [MaybeUninit<u8>]) -> Result<&mut [u8], Box<dyn Error>> {
        if dest.len() != self.lease.size {
            return Err("SHM staging size mismatch".into());
        }
        with_buffer_contents(&self.lease.buffer, |source, len, data| {
            let offset = data.offset as usize;
            let stride = data.stride as usize;
            let row = (data.width as usize)
                .checked_mul(4)
                .ok_or("SHM row size overflow")?;
            let end = stride
                .checked_mul((data.height as usize).checked_sub(1).ok_or("empty SHM image")?)
                .and_then(|last| last.checked_add(row))
                .and_then(|end| end.checked_add(offset))
                .ok_or("SHM buffer extent overflow")?;
            if stride < row || end > len {
                return Err("invalid SHM row layout");
            }
            for (y, target) in dest.chunks_exact_mut(row).enumerate() {
                // SAFETY: the immutable buffer metadata was checked at pool creation
                // and the last row fits the mapping. Staging is a distinct allocation.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        source.add(offset + y * stride),
                        target.as_mut_ptr().cast(),
                        row,
                    );
                }
            }
            Ok(())
        })??;
        // SAFETY: the checked row count filled the entire slice, and the pool
        // did not fault. The SHM lease can now be released independently.
        Ok(unsafe { dest.assume_init_mut() })
    }
}

impl BufferHandler for ProtocolState {
    fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
        self.shm_leases.buffers.remove(&buffer.id());
        self.dmabuf_leases.destroyed(buffer);
    }
}

impl ShmHandler for ProtocolState {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

smithay::reexports::wayland_server::delegate_global_dispatch!(
    ProtocolState: [wl_shm::WlShm: ()] => ShmState
);
smithay::reexports::wayland_server::delegate_dispatch!(
    ProtocolState: [WlBuffer: ShmBufferUserData] => ShmState
);

impl Dispatch<wl_shm::WlShm, (), ProtocolState> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        shm: &wl_shm::WlShm,
        request: wl_shm::Request,
        data: &(),
        display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm::Request::CreatePool { size, .. } = &request
            && (*size <= 0 || *size as usize > MAX_SHM_BYTES)
        {
            shm.post_error(
                wl_shm::Error::InvalidStride,
                "wl_shm_pool size exceeds Axial limit",
            );
            return;
        }

        <ShmState as Dispatch<wl_shm::WlShm, (), Self>>::request(
            state, client, shm, request, data, display, data_init,
        );
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ShmPoolUserData, ProtocolState> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        pool: &wl_shm_pool::WlShmPool,
        request: wl_shm_pool::Request,
        data: &ShmPoolUserData,
        display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm_pool::Request::Resize { size } = &request
            && (*size <= 0 || *size as usize > MAX_SHM_BYTES)
        {
            pool.post_error(
                wl_shm::Error::InvalidFd,
                "wl_shm_pool size exceeds Axial limit",
            );
            return;
        }

        <ShmState as Dispatch<wl_shm_pool::WlShmPool, ShmPoolUserData, Self>>::request(
            state, client, pool, request, data, display, data_init,
        );
    }
}
