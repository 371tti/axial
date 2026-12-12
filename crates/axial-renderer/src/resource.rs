use std::{mem::MaybeUninit, os::fd::FromRawFd, rc::Rc, slice};

use ash::{vk, vk::Handle};

use super::{COLOR_FORMAT, DMA_BUF, RenderTargetInfo, Result, TEXTURE_FORMAT, device::Vulkan};

// Includes padding, the two output images and all live staging/readback allocations.
const MAX_ALLOCATED_BYTES: u64 = 1024 * 1024 * 1024;

struct Allocation {
    gpu: Rc<Vulkan>,
    handle: vk::DeviceMemory,
    bytes: u64,
    coherent: bool,
}

impl Allocation {
    fn new(gpu: &Rc<Vulkan>) -> Self {
        Self {
            gpu: Rc::clone(gpu),
            handle: vk::DeviceMemory::null(),
            bytes: 0,
            coherent: false,
        }
    }

    fn allocate(
        &mut self,
        req: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
        mut dedicated: vk::MemoryDedicatedAllocateInfo<'_>,
        export: bool,
    ) -> Result<()> {
        let gpu = &self.gpu;
        if req.size > gpu.max_allocation_size
            || req.size > MAX_ALLOCATED_BYTES - gpu.allocated_bytes.get()
            || gpu.allocations.get() >= gpu.limits.max_memory_allocation_count
        {
            return Err("renderer memory allocation limit exceeded".into());
        }
        let types = &gpu.memory.memory_types[..gpu.memory.memory_type_count as usize];
        let (index, ty) = types
            .iter()
            .enumerate()
            .find(|(i, ty)| {
                req.memory_type_bits & (1 << i) != 0 && ty.property_flags.contains(flags)
            })
            .ok_or("no compatible Vulkan memory type")?;
        let mut export_info = vk::ExportMemoryAllocateInfo::default().handle_types(DMA_BUF);
        let mut info = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(index as u32)
            .push_next(&mut dedicated);
        if export {
            info = info.push_next(&mut export_info);
        }
        self.handle = unsafe { gpu.device.allocate_memory(&info, None)? };
        self.bytes = req.size;
        self.coherent = ty
            .property_flags
            .contains(vk::MemoryPropertyFlags::HOST_COHERENT);
        gpu.allocations.set(gpu.allocations.get() + 1);
        gpu.allocated_bytes
            .set(gpu.allocated_bytes.get() + self.bytes);
        Ok(())
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            let gpu = &self.gpu;
            unsafe { gpu.device.free_memory(self.handle, None) };
            gpu.allocated_bytes
                .set(gpu.allocated_bytes.get() - self.bytes);
            gpu.allocations.set(gpu.allocations.get() - 1);
        }
    }
}

pub(super) const COLOR_RANGE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

pub(super) struct Image {
    memory: Allocation,
    pub handle: vk::Image,
    pub view: vk::ImageView,
    pub extent: vk::Extent3D,
}

impl Image {
    pub fn target(gpu: &Rc<Vulkan>, extent: vk::Extent2D) -> Result<Self> {
        let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
        if gpu.scanout.is_none() {
            usage |= vk::ImageUsageFlags::TRANSFER_SRC;
        }
        Self::new(gpu, extent, COLOR_FORMAT, usage)
    }

    pub fn texture(gpu: &Rc<Vulkan>, extent: vk::Extent2D) -> Result<Self> {
        Self::new(
            gpu,
            extent,
            TEXTURE_FORMAT,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
        )
    }

    fn new(
        gpu: &Rc<Vulkan>,
        extent: vk::Extent2D,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
    ) -> Result<Self> {
        let device = &gpu.device;
        let extent = vk::Extent3D {
            width: extent.width,
            height: extent.height,
            depth: 1,
        };
        let mut info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(extent)
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let mut modifiers;
        let mut external;
        let scanout = gpu
            .scanout
            .as_ref()
            .filter(|_| usage.contains(vk::ImageUsageFlags::COLOR_ATTACHMENT));
        if let Some(scanout) = scanout {
            modifiers = vk::ImageDrmFormatModifierListCreateInfoEXT::default()
                .drm_format_modifiers(&scanout.modifiers);
            external = vk::ExternalMemoryImageCreateInfo::default().handle_types(DMA_BUF);
            info = info
                .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                .push_next(&mut modifiers)
                .push_next(&mut external);
        }
        let mut image = Self {
            memory: Allocation::new(gpu),
            handle: unsafe { device.create_image(&info, None)? },
            view: vk::ImageView::null(),
            extent,
        };
        image.memory.allocate(
            unsafe { device.get_image_memory_requirements(image.handle) },
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
            vk::MemoryDedicatedAllocateInfo::default().image(image.handle),
            scanout.is_some(),
        )?;
        unsafe { device.bind_image_memory(image.handle, image.memory.handle, 0)? };
        let view_info = vk::ImageViewCreateInfo::default()
            .image(image.handle)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(COLOR_RANGE);
        image.view = unsafe { device.create_image_view(&view_info, None)? };
        Ok(image)
    }

    pub fn belongs_to(&self, gpu: &Rc<Vulkan>) -> bool {
        Rc::ptr_eq(&self.memory.gpu, gpu)
    }

    pub fn export(&self) -> Result<RenderTargetInfo> {
        let gpu = &self.memory.gpu;
        let scanout = gpu.scanout.as_ref().ok_or("renderer has no DRM scanout")?;
        let modifier_api =
            ash::ext::image_drm_format_modifier::Device::new(&gpu.instance, &gpu.device);
        let mut properties = vk::ImageDrmFormatModifierPropertiesEXT::default();
        unsafe {
            modifier_api.get_image_drm_format_modifier_properties(self.handle, &mut properties)?
        };
        let modifier = properties.drm_format_modifier;
        if !scanout.modifiers.contains(&modifier) {
            return Err("driver selected a DRM modifier outside the negotiated list".into());
        }
        // For DRM_FORMAT_MODIFIER_EXT tiling this queries the backing memory plane,
        // even for single-plane BGRA and even when the selected modifier is LINEAR.
        let plane =
            vk::ImageSubresource::default().aspect_mask(vk::ImageAspectFlags::MEMORY_PLANE_0_EXT);
        let layout = unsafe { gpu.device.get_image_subresource_layout(self.handle, plane) };
        let minimum_pitch = u64::from(self.extent.width) * 4;
        if layout.row_pitch < minimum_pitch
            || layout
                .offset
                .checked_add(layout.size)
                .is_none_or(|end| end > self.memory.bytes)
        {
            return Err("invalid Vulkan DRM memory plane layout".into());
        }
        let fd_info = vk::MemoryGetFdInfoKHR::default()
            .memory(self.memory.handle)
            .handle_type(DMA_BUF);
        let external_fd = ash::khr::external_memory_fd::Device::new(&gpu.instance, &gpu.device);
        Ok(RenderTargetInfo {
            fd: unsafe { std::os::fd::OwnedFd::from_raw_fd(external_fd.get_memory_fd(&fd_info)?) },
            size: [self.extent.width, self.extent.height],
            format: scanout.format,
            modifier,
            pitch: layout.row_pitch.try_into()?,
            offset: layout.offset.try_into()?,
        })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        let device = &self.memory.gpu.device;
        unsafe {
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.handle, None);
        }
    }
}

pub(super) struct Buffer {
    pub handle: vk::Buffer,
    memory: Allocation,
    len: usize,
}

impl Buffer {
    pub fn new(gpu: &Rc<Vulkan>, len: usize, usage: vk::BufferUsageFlags) -> Result<Self> {
        let device = &gpu.device;
        let info = vk::BufferCreateInfo::default()
            .size(len as u64)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let mut buffer = Self {
            handle: unsafe { device.create_buffer(&info, None)? },
            memory: Allocation::new(gpu),
            len,
        };
        buffer.memory.allocate(
            unsafe { device.get_buffer_memory_requirements(buffer.handle) },
            vk::MemoryPropertyFlags::HOST_VISIBLE,
            vk::MemoryDedicatedAllocateInfo::default().buffer(buffer.handle),
            false,
        )?;
        unsafe { device.bind_buffer_memory(buffer.handle, buffer.memory.handle, 0)? };
        Ok(buffer)
    }

    fn map(&self) -> Result<*mut u8> {
        Ok(unsafe {
            self.memory
                .gpu
                .device
                .map_memory(
                    self.memory.handle,
                    0,
                    vk::WHOLE_SIZE,
                    vk::MemoryMapFlags::empty(),
                )?
                .cast()
        })
    }

    fn range(&self) -> vk::MappedMemoryRange<'_> {
        vk::MappedMemoryRange::default()
            .memory(self.memory.handle)
            .offset(0)
            .size(vk::WHOLE_SIZE)
    }

    pub fn fill(
        &mut self,
        fill: impl FnOnce(&mut [MaybeUninit<u8>]) -> Result<&mut [u8]>,
    ) -> Result<()> {
        let data = self.map()?;
        let device = &self.memory.gpu.device;
        // The returned initialized slice must cover this exact staging allocation.
        let result = (|| {
            let dest = unsafe { slice::from_raw_parts_mut(data.cast(), self.len) };
            let written = fill(dest)?;
            if written.as_ptr() != data || written.len() != self.len {
                return Err("incomplete texture staging write".into());
            }
            if !self.memory.coherent {
                unsafe { device.flush_mapped_memory_ranges(&[self.range()])? };
            }
            Ok(())
        })();
        unsafe { device.unmap_memory(self.memory.handle) };
        result
    }

    pub fn read(self) -> Result<Vec<u8>> {
        let data = self.map()?;
        let device = &self.memory.gpu.device;
        let result = (|| {
            if !self.memory.coherent {
                unsafe { device.invalidate_mapped_memory_ranges(&[self.range()])? };
            }
            // The full buffer has been copied and its submission fence has signalled.
            let mut pixels = Vec::new();
            pixels.try_reserve_exact(self.len)?;
            unsafe { pixels.extend_from_slice(slice::from_raw_parts(data, self.len)) };
            Ok(pixels)
        })();
        unsafe { device.unmap_memory(self.memory.handle) };
        result
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { self.memory.gpu.device.destroy_buffer(self.handle, None) };
    }
}
