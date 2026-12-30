use crate::{
    Decoder,
    codec::Codec,
    gpu::{KEEP_OWNER, Mode, image_2d},
};
use anyhow::{Context, Result, ensure};
use ash::{khr, vk};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

const BGRA: vk::Format = vk::Format::B8G8R8A8_UNORM;

pub struct Presenter<W> {
    decoder: Decoder,
    api: khr::swapchain::Device,
    chain: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    finished: Vec<vk::Semaphore>,
    acquire: vk::Semaphore,
    image: vk::Image,
    extent: vk::Extent2D,
    // Drop the window after the decoder has destroyed its Vulkan surface.
    _window: W,
}
impl<W: HasDisplayHandle + HasWindowHandle> Presenter<W> {
    pub fn new(window: W, size: [u32; 2], stats: bool) -> Result<Self> {
        let handles = (
            window
                .display_handle()
                .context("get display handle")?
                .as_raw(),
            window
                .window_handle()
                .context("get window handle")?
                .as_raw(),
        );
        let mut video = Codec::new(Mode::Decode(Some(handles)), size)?;
        let g = &mut video.gpu;
        if stats {
            let props = unsafe { g.instance.api.get_physical_device_properties(g.physical) };
            eprintln!(
                "video GPU={} Vulkan Video AV1 Main NV12 {}x{}",
                props.device_name_as_c_str()?.to_string_lossy(),
                size[0],
                size[1],
            );
        }
        let formats = unsafe {
            g.instance
                .wsi
                .get_physical_device_surface_formats(g.physical, g.instance.surface)?
        };
        ensure!(
            formats
                .iter()
                .any(|f| f.format == BGRA && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR),
            "window needs BGRA8 UNORM sRGB"
        );
        let image = g.local_image(
            &image_2d(video.size, BGRA)
                .usage(vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST),
        )?;
        let api = khr::swapchain::Device::load(&g.instance.api, g);
        let acquire = unsafe { g.create_semaphore(&Default::default(), None)? };
        Ok(Self {
            decoder: Decoder::new(video),
            api,
            chain: Default::default(),
            images: vec![],
            finished: vec![],
            acquire,
            image,
            extent: Default::default(),
            _window: window,
        })
    }

    fn resize(&mut self, desired: vk::Extent2D) -> Result<()> {
        let g = &self.decoder.video.gpu;
        unsafe {
            let surface = g.instance.surface;
            let caps = g
                .instance
                .wsi
                .get_physical_device_surface_capabilities(g.physical, surface)?;
            let extent = if caps.current_extent.width == u32::MAX {
                desired
            } else {
                caps.current_extent
            };
            if extent.width == 0 || extent.height == 0 {
                self.extent = Default::default();
                return Ok(());
            }
            ensure!(
                caps.supported_usage_flags
                    .contains(vk::ImageUsageFlags::TRANSFER_DST),
                "surface does not support transfer"
            );
            let mut count = caps.min_image_count.max(3);
            if caps.max_image_count != 0 {
                count = count.min(caps.max_image_count);
            }
            let info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(count)
                .image_format(BGRA)
                .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::TRANSFER_DST)
                .pre_transform(caps.current_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(vk::PresentModeKHR::FIFO)
                .clipped(true)
                .old_swapchain(self.chain);
            g.queue_wait_idle(g.work.handle)?;
            let new = self.api.create_swapchain(&info, None)?;
            self.api.destroy_swapchain(self.chain, None);
            self.chain = new;
            self.extent = extent;
            self.images = self.api.get_swapchain_images(new)?;
            for s in self.finished.drain(..) {
                g.destroy_semaphore(s, None);
            }
            for _ in &self.images {
                self.finished
                    .push(g.create_semaphore(&Default::default(), None)?);
            }
        }
        Ok(())
    }

    pub fn present(&mut self, frame: &[u8], [width, height]: [u32; 2]) -> Result<bool> {
        if width == 0 || height == 0 {
            return Ok(false);
        }
        let requested = vk::Extent2D { width, height };
        if requested != self.extent {
            self.resize(requested)?;
        }
        if self.extent.width == 0 {
            return Ok(false);
        }
        let acquired = unsafe {
            self.api
                .acquire_next_image(self.chain, 1_000_000_000, self.acquire, vk::Fence::null())
        };
        let i = match acquired {
            Ok((i, _)) => i,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.extent = Default::default();
                return Ok(false);
            }
            Err(e) => return Err(e).context("acquire video surface"),
        };
        let (cmd, key) = self.decoder.decode(frame)?;
        let g = &self.decoder.video.gpu;
        let size = self.decoder.video.size;

        let dst = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let src = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
        let sub = vk::ImageSubresourceLayers::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .layer_count(1);
        let swap = self.images[i as usize];
        let bounds = |e: vk::Extent2D| {
            [
                vk::Offset3D::default(),
                vk::Offset3D {
                    x: e.width as i32,
                    y: e.height as i32,
                    z: 1,
                },
            ]
        };
        unsafe {
            g.work_barrier(
                vk::AccessFlags2::SHADER_WRITE,
                vk::AccessFlags2::TRANSFER_READ,
            );
            g.transition(cmd, self.image, vk::ImageLayout::UNDEFINED, dst, KEEP_OWNER);
            let copy = vk::BufferImageCopy::default()
                .image_subresource(sub)
                .image_extent(vk::Extent3D {
                    width: size.width,
                    height: size.height,
                    depth: 1,
                });
            g.cmd_copy_buffer_to_image(cmd, self.decoder.video.packed, self.image, dst, &[copy]);
            g.transition(cmd, self.image, dst, src, KEEP_OWNER);
            g.transition(cmd, swap, vk::ImageLayout::UNDEFINED, dst, KEEP_OWNER);
            let blit = vk::ImageBlit::default()
                .src_subresource(sub)
                .src_offsets(bounds(size))
                .dst_subresource(sub)
                .dst_offsets(bounds(self.extent));
            g.cmd_blit_image(cmd, self.image, src, swap, dst, &[blit], vk::Filter::LINEAR);
            g.transition(cmd, swap, dst, vk::ImageLayout::PRESENT_SRC_KHR, KEEP_OWNER);
            let done = self.finished[i as usize];
            g.execute(g.codec, g.work, Some(self.acquire), Some(done))?;
            let result = self.api.queue_present(
                g.work.handle,
                &vk::PresentInfoKHR::default()
                    .swapchains(&[self.chain])
                    .image_indices(&[i])
                    .wait_semaphores(&[done]),
            );
            match result {
                Ok(false) => {}
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) | Ok(true) => {
                    self.extent = Default::default()
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(key)
    }
}
impl<W> Drop for Presenter<W> {
    fn drop(&mut self) {
        let g = &self.decoder.video.gpu;
        unsafe {
            let _ = g.device_wait_idle();
            g.destroy_semaphore(self.acquire, None);
            for &s in &self.finished {
                g.destroy_semaphore(s, None);
            }
            self.api.destroy_swapchain(self.chain, None);
        }
    }
}
