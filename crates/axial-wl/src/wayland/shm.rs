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
        backend::{ClientId, ObjectId},
        protocol::{
            wl_buffer::{self, WlBuffer},
            wl_shm, wl_shm_pool,
        },
    },
    wayland::{
        buffer::BufferHandler,
        shm::{ShmBufferUserData, ShmHandler, ShmPoolUserData, ShmState, with_buffer_contents},
        single_pixel_buffer::SinglePixelBufferUserData,
    },
};

use super::{ProtocolState, forward::Forward, surface::Releases};

const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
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
    pixel: Option<[u8; 4]>,
    lease: Arc<Lease>,
    releases: Releases,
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
        let pixel = smithay::wayland::single_pixel_buffer::get_single_pixel_buffer(&buffer)
            .ok()
            .map(|pixel| {
                let [r, g, b, a] = pixel.rgba8888();
                [b, g, r, a]
            });
        let (width, height, format, size) = if pixel.is_some() {
            (1, 1, ShmFormat::Argb8888, 4)
        } else {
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
                (width > 0 && height > 0 && stride >= row && end <= len && size <= MAX_IMAGE_BYTES)
                    .then_some((width as u32, height as u32, data.format, size))
            })?
            .ok_or("invalid SHM buffer dimensions or row layout")?;
            let format = match format {
                wl_shm::Format::Argb8888 => ShmFormat::Argb8888,
                wl_shm::Format::Xrgb8888 => ShmFormat::Xrgb8888,
                _ => return Err("unsupported SHM format".into()),
            };
            (width, height, format, size)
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
            pixel,
            lease,
            releases: Releases::default(),
        })
    }
}

impl ShmContent {
    pub(super) fn buffer(&self) -> &WlBuffer {
        &self.lease.buffer
    }

    pub(super) fn committed(&mut self, releases: Releases) {
        self.lease.committed.store(true, Ordering::Relaxed);
        self.releases = releases;
    }

    /// Copy each row directly into tightly packed renderer staging. No client
    /// pointer or reference outlives Smithay’s SIGBUS-protected access.
    pub fn copy_to<'a>(
        self,
        rects: &[[u32; 4]],
        dest: &'a mut [MaybeUninit<u8>],
    ) -> Result<&'a mut [u8], Box<dyn Error>> {
        if let Some(pixel) = self.pixel {
            return Ok(dest.write_copy_of_slice(&pixel));
        }
        // Attach checked the last byte. Buffer metadata is immutable and pools only grow.
        with_buffer_contents(
            &self.lease.buffer,
            |source, _, data| -> Result<(), &'static str> {
                let stride = data.stride as usize;
                let mut remaining = &mut *dest;
                for &[x, y, r, b] in rects {
                    if x >= r || y >= b || r > data.width as u32 || b > data.height as u32 {
                        return Err("invalid SHM copy bounds");
                    }
                    let offset = data.offset as usize + y as usize * stride + x as usize * 4;
                    let row = (r - x) as usize * 4;
                    let (pixels, rest) = remaining
                        .split_at_mut_checked(row * (b - y) as usize)
                        .ok_or("SHM staging too short")?;
                    remaining = rest;
                    for (i, target) in pixels.chunks_exact_mut(row).enumerate() {
                        // SAFETY: the rectangle fits the validated mapping. Staging
                        // is distinct and the destination row is exactly this long.
                        unsafe {
                            std::ptr::copy_nonoverlapping(
                                source.add(offset + i * stride),
                                target.as_mut_ptr().cast(),
                                row,
                            );
                        }
                    }
                }
                if !remaining.is_empty() {
                    return Err("incomplete SHM staging copy");
                }
                Ok(())
            },
        )??;
        // SAFETY: the checked row count filled the entire slice, and the pool
        // did not fault. The SHM lease can now be released independently.
        Ok(unsafe { dest.assume_init_mut() })
    }
}

impl Forward<ShmBufferUserData> for WlBuffer {}
impl Forward<smithay::backend::allocator::dmabuf::Dmabuf> for WlBuffer {}

// Smithay handles only the explicit destroy request for single-pixel buffers.
// Use the resource destructor for both that request and client disconnect.
impl Dispatch<WlBuffer, SinglePixelBufferUserData> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        _: &SinglePixelBufferUserData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(state: &mut Self, _: ClientId, buffer: &WlBuffer, _: &SinglePixelBufferUserData) {
        state.buffer_destroyed(buffer);
    }
}

impl BufferHandler for ProtocolState {
    fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
        self.icons.buffer_destroyed(buffer);
        self.shm_leases.buffers.remove(&buffer.id());
        self.dmabuf_leases.destroyed(buffer);
    }
}

impl ShmHandler for ProtocolState {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

// A client pool can hold many buffers. Bound the bytes we copy at attach.
impl<U> super::forward::Forward<U> for wl_shm::WlShm {}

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
        // Smithay 0.7 reports zero size but continues into a NonZeroUsize unwrap.
        if let wl_shm_pool::Request::Resize { size } = &request
            && *size <= 0
        {
            pool.post_error(
                wl_shm::Error::InvalidFd,
                "wl_shm_pool size must be positive",
            );
            return;
        }

        smithay::wayland::Dispatch2::request(
            data, state, client, pool, request, display, data_init,
        );
    }
}

#[test]
fn disconnect_retires_single_pixel_buffers_without_destroy() -> Result<(), Box<dyn Error>> {
    use super::{ClientState, WaylandControl};
    use std::os::unix::net::UnixStream;

    let mut wl = WaylandControl::for_test()?;
    let (server, peer) = UnixStream::pair()?;
    let mut display = wl.display_handle();
    let client = display.insert_client(server, Arc::new(ClientState::default()))?;
    wl.clients.push_back(client.id());
    let buffer = client.create_resource::<WlBuffer, _, ProtocolState>(
        &display,
        1,
        SinglePixelBufferUserData {
            r: 0,
            g: 0,
            b: 0,
            a: u32::MAX,
        },
    )?;
    let content = wl.state.shm_leases.attach(buffer)?;
    assert_eq!(wl.state.shm_leases.buffers.len(), 1);
    drop(peer);
    wl.dispatch()?;
    assert!(wl.state.shm_leases.buffers.is_empty());
    assert_eq!(
        content.copy_to(&[], &mut [MaybeUninit::uninit(); 4])?,
        &[0, 0, 0, 255]
    );
    Ok(())
}
