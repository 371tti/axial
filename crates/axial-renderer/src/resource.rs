use std::{
    mem::MaybeUninit,
    os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
    rc::Rc,
    slice,
};

use ash::{vk, vk::Handle};

use super::{COLOR_FORMAT, DMA_BUF, DmabufInfo, Result, TEXTURE_FORMAT, device::Vulkan};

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
        mut req: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
        mut dedicated: vk::MemoryDedicatedAllocateInfo<'_>,
        import: Option<OwnedFd>,
        export: bool,
    ) -> Result<u32> {
        let gpu = &self.gpu;
        if req.size > gpu.max_allocation_size
            || req.size > MAX_ALLOCATED_BYTES - gpu.allocated_bytes.get()
            || gpu.allocations.get() >= gpu.limits.max_memory_allocation_count
        {
            return Err("renderer memory allocation limit exceeded".into());
        }
        let mut import_info = vk::ImportMemoryFdInfoKHR::default();
        if let Some(fd) = &import {
            let api = ash::khr::external_memory_fd::Device::new(&gpu.instance, &gpu.device);
            let mut props = vk::MemoryFdPropertiesKHR::default();
            unsafe { api.get_memory_fd_properties(DMA_BUF, fd.as_raw_fd(), &mut props)? };
            req.memory_type_bits &= props.memory_type_bits;
            import_info = import_info.handle_type(DMA_BUF).fd(fd.as_raw_fd());
        }
        let types = &gpu.memory.memory_types[..gpu.memory.memory_type_count as usize];
        let (index, ty) = types
            .iter()
            .enumerate()
            .filter(|(i, ty)| {
                req.memory_type_bits & (1 << i) != 0 && ty.property_flags.contains(flags)
            })
            // Reading an entire 4K frame from write-combined memory stalls the CPU.
            .min_by_key(|(_, ty)| {
                flags.contains(vk::MemoryPropertyFlags::HOST_VISIBLE)
                    && !ty
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::HOST_CACHED)
            })
            .ok_or("no compatible Vulkan memory type")?;
        let mut info = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(index as u32)
            .push_next(&mut dedicated);
        let mut export_info = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
        if export {
            info = info.push_next(&mut export_info);
        }
        if import.is_some() {
            info = info.push_next(&mut import_info);
        }
        self.handle = unsafe { gpu.device.allocate_memory(&info, None)? };
        // Vulkan owns the fd only after vkAllocateMemory succeeds.
        if let Some(fd) = import {
            let _ = fd.into_raw_fd();
        }
        self.bytes = req.size;
        self.coherent = ty
            .property_flags
            .contains(vk::MemoryPropertyFlags::HOST_COHERENT);
        gpu.allocations.set(gpu.allocations.get() + 1);
        gpu.allocated_bytes
            .set(gpu.allocated_bytes.get() + self.bytes);
        Ok(index as u32)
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
    pub fn target(
        gpu: &Rc<Vulkan>,
        extent: vk::Extent2D,
        buffer: Option<DmabufInfo>,
    ) -> Result<Self> {
        if let Some(target) = &buffer {
            let scanout = gpu.scanout.as_ref().unwrap();
            if target.size != [extent.width, extent.height]
                || target.format != scanout.format
                || !scanout.modifiers.contains(&target.modifier)
                || target.pitch < extent.width * 4
            {
                return Err("DMA-BUF does not match the negotiated render target".into());
            }
        }
        let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
        if buffer.is_none() || gpu.scanout.as_ref().unwrap().capture {
            usage |= vk::ImageUsageFlags::TRANSFER_SRC;
        }
        Self::new(gpu, extent, COLOR_FORMAT, usage, buffer)
    }

    pub fn texture(gpu: &Rc<Vulkan>, extent: vk::Extent2D) -> Result<Self> {
        Self::new(
            gpu,
            extent,
            TEXTURE_FORMAT,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            None,
        )
    }

    pub(super) fn new(
        gpu: &Rc<Vulkan>,
        extent: vk::Extent2D,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        buffer: Option<DmabufInfo>,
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
        let plane;
        let mut modifier;
        let mut external;
        if let Some(target) = &buffer {
            plane = [vk::SubresourceLayout::default()
                .offset(target.offset.into())
                .row_pitch(target.pitch.into())];
            modifier = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
                .drm_format_modifier(target.modifier)
                .plane_layouts(&plane);
            external = vk::ExternalMemoryImageCreateInfo::default().handle_types(DMA_BUF);
            info = info
                .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                .push_next(&mut modifier)
                .push_next(&mut external);
        }
        let mut image = Self {
            memory: Allocation::new(gpu),
            handle: unsafe { device.create_image(&info, None)? },
            view: vk::ImageView::null(),
            extent,
        };
        let req = unsafe { device.get_image_memory_requirements(image.handle) };
        let import = if let Some(target) = buffer {
            let plane = vk::ImageSubresource::default()
                .aspect_mask(vk::ImageAspectFlags::MEMORY_PLANE_0_EXT);
            let layout = unsafe { device.get_image_subresource_layout(image.handle, plane) };
            let file = std::fs::File::from(target.fd);
            let size = file.metadata()?.len();
            if req.size > size
                || layout.offset != u64::from(target.offset)
                || layout.row_pitch != u64::from(target.pitch)
                || layout
                    .offset
                    .checked_add(layout.size)
                    .is_none_or(|end| end > req.size)
            {
                return Err(format!(
                    "Vulkan image layout {layout:?} needs {} bytes, DMA-BUF has {size}",
                    req.size
                )
                .into());
            }
            Some(file.into())
        } else {
            None
        };
        image.memory.allocate(
            req,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
            vk::MemoryDedicatedAllocateInfo::default().image(image.handle),
            import,
            false,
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

    pub fn import_texture(gpu: &Rc<Vulkan>, buffer: DmabufInfo) -> Result<Self> {
        let [width, height] = buffer.size;
        if width == 0
            || height == 0
            || width.max(height) > gpu.limits.max_image_dimension2_d
            || buffer.pitch < width * 4
        {
            return Err("invalid DMA-BUF texture extent or pitch".into());
        }
        Self::new(
            gpu,
            vk::Extent2D { width, height },
            TEXTURE_FORMAT,
            vk::ImageUsageFlags::SAMPLED,
            Some(buffer),
        )
    }

    pub fn belongs_to(&self, gpu: &Rc<Vulkan>) -> bool {
        Rc::ptr_eq(&self.memory.gpu, gpu)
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
    pub(super) len: usize,
}

impl Buffer {
    pub fn new(gpu: &Rc<Vulkan>, len: usize, usage: vk::BufferUsageFlags) -> Result<Self> {
        Ok(Self::allocate(gpu, len, usage, false)?.0)
    }

    fn allocate(
        gpu: &Rc<Vulkan>,
        len: usize,
        usage: vk::BufferUsageFlags,
        export: bool,
    ) -> Result<(Self, u32)> {
        let device = &gpu.device;
        let mut external = vk::ExternalMemoryBufferCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
        let mut info = vk::BufferCreateInfo::default()
            .size(len as u64)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        if export {
            info = info.push_next(&mut external);
        }
        let mut buffer = Self {
            handle: unsafe { device.create_buffer(&info, None)? },
            memory: Allocation::new(gpu),
            len,
        };
        let index = buffer.memory.allocate(
            unsafe { device.get_buffer_memory_requirements(buffer.handle) },
            if export {
                vk::MemoryPropertyFlags::DEVICE_LOCAL
            } else {
                vk::MemoryPropertyFlags::HOST_VISIBLE
            },
            vk::MemoryDedicatedAllocateInfo::default().buffer(buffer.handle),
            None,
            export,
        )?;
        unsafe { device.bind_buffer_memory(buffer.handle, buffer.memory.handle, 0)? };
        Ok((buffer, index))
    }

    pub fn belongs_to(&self, gpu: &Rc<Vulkan>) -> bool {
        Rc::ptr_eq(&self.memory.gpu, gpu)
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

    pub fn read<T>(&self, consume: impl FnOnce(&[u8]) -> T) -> Result<T> {
        let data = self.map()?;
        let device = &self.memory.gpu.device;
        let result = (|| {
            if !self.memory.coherent {
                unsafe { device.invalidate_mapped_memory_ranges(&[self.range()])? };
            }
            // The full buffer has been copied and its submission fence has signalled.
            Ok(consume(unsafe { slice::from_raw_parts(data, self.len) }))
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

impl super::Renderer {
    pub fn stream_buffer(
        &self,
        size: [u32; 2],
    ) -> Result<(super::StreamBuffer, super::StreamDescriptor)> {
        let gpu = &self.vulkan;
        let uuid = gpu
            .export_uuid
            .ok_or("Vulkan OPAQUE_FD buffer export unavailable")?;
        let len = super::byte_len(size[0], size[1])?;
        let (buffer, memory_type) = Buffer::allocate(gpu, len, super::stream_usage(), true)?;
        let api = ash::khr::external_memory_fd::Device::new(&gpu.instance, &gpu.device);
        let info = vk::MemoryGetFdInfoKHR::default()
            .memory(buffer.memory.handle)
            .handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
        // A successful export gives the caller ownership of a new descriptor.
        let fd = unsafe { OwnedFd::from_raw_fd(api.get_memory_fd(&info)?) };
        let descriptor = super::StreamDescriptor {
            fd,
            bytes: buffer.memory.bytes,
            memory_type,
            uuid,
        };
        Ok((
            super::StreamBuffer {
                buffer: Rc::new(buffer),
                used: Default::default(),
            },
            descriptor,
        ))
    }
}
