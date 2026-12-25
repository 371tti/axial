use std::{
    mem::MaybeUninit,
    os::fd::{AsRawFd, IntoRawFd, OwnedFd},
    rc::Rc,
    slice,
};

use ash::{vk, vk::Handle};

use super::{
    DMA_BUF, DmabufInfo, Region, Renderer, Result, ScanoutUsage, TEXTURE_FORMAT,
    damage::{Area, COPY_RECTS},
    device::Vulkan,
};

// Imported DMA-BUFs already have backing storage. Keep staging and readback
// available even when clients retain many large swapchain images.
const MAX_OWNED_BYTES: u64 = 1024 * 1024 * 1024;

struct Allocation {
    gpu: Rc<Vulkan>,
    handle: vk::DeviceMemory,
    bytes: u64,
    import_heap: Option<usize>,
    coherent: bool,
}

impl Allocation {
    fn new(gpu: &Rc<Vulkan>) -> Self {
        Self {
            gpu: Rc::clone(gpu),
            handle: vk::DeviceMemory::null(),
            bytes: 0,
            import_heap: None,
            coherent: false,
        }
    }

    fn usage(&self) -> &std::cell::Cell<u64> {
        match self.import_heap {
            Some(heap) => &self.gpu.imported_bytes[heap],
            None => &self.gpu.owned_bytes,
        }
    }

    fn allocate(
        &mut self,
        mut req: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
        mut dedicated: vk::MemoryDedicatedAllocateInfo<'_>,
        import: Option<OwnedFd>,
    ) -> Result<u32> {
        let gpu = &self.gpu;
        if req.size > gpu.max_allocation_size {
            return Err(format!(
                "Vulkan allocation of {} bytes exceeds device limit {}",
                req.size, gpu.max_allocation_size
            )
            .into());
        }
        if gpu.allocations.get() >= gpu.limits.max_memory_allocation_count {
            return Err(format!(
                "Vulkan allocation count limit reached ({})",
                gpu.allocations.get()
            )
            .into());
        }
        let mut import_info = vk::ImportMemoryFdInfoKHR::default();
        if let Some(fd) = &import {
            let api = ash::khr::external_memory_fd::Device::new(&gpu.instance.raw, &gpu.device);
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
        self.import_heap = import.as_ref().map(|_| ty.heap_index as usize);
        let (kind, limit) = match self.import_heap {
            Some(heap) => ("DMA-BUF import", gpu.memory.memory_heaps[heap].size / 2),
            None => ("renderer-owned memory", MAX_OWNED_BYTES),
        };
        let used = self.usage().get();
        if req.size > limit - used {
            return Err(format!(
                "{kind} limit exceeded: heap={} used={used} requested={} limit={limit} bytes",
                ty.heap_index, req.size
            )
            .into());
        }
        let mut info = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(index as u32)
            .push_next(&mut dedicated);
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
        self.usage().set(used + self.bytes);
        Ok(index as u32)
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            let gpu = &self.gpu;
            unsafe { gpu.device.free_memory(self.handle, None) };
            self.usage().set(self.usage().get() - self.bytes);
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
        buffer: Option<(&super::device::Scanout, DmabufInfo)>,
    ) -> Result<(Self, Option<Self>)> {
        let mut copy = None;
        if let Some((scanout, target)) = buffer {
            if target.size != [extent.width, extent.height]
                || target.format != scanout.format
                || !scanout.modifiers.contains(&target.modifier)
                || target.pitch < extent.width * 4
            {
                return Err("DMA-BUF does not match the negotiated render target".into());
            }
            let (format, usage, _) = scanout.usage.image();
            let external = Self::new(gpu, extent, format, usage, Some(target))?;
            if scanout.usage != ScanoutUsage::Copy {
                return Ok((external, None));
            }
            copy = Some(external);
        }
        let (format, usage, _) = ScanoutUsage::Readable.image();
        Ok((Self::new(gpu, extent, format, usage, None)?, copy))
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
        // A transfer-only scanout image can reside on the display adapter.
        let transfer_only = usage == vk::ImageUsageFlags::TRANSFER_DST;
        image.memory.allocate(
            req,
            if transfer_only {
                vk::MemoryPropertyFlags::empty()
            } else {
                vk::MemoryPropertyFlags::DEVICE_LOCAL
            },
            vk::MemoryDedicatedAllocateInfo::default().image(image.handle),
            import,
        )?;
        unsafe { device.bind_image_memory(image.handle, image.memory.handle, 0)? };
        if transfer_only {
            return Ok(image);
        }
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
        let mut usage = vk::ImageUsageFlags::SAMPLED;
        if buffer.format == super::DRM_FORMAT_XRGB8888
            && gpu.capture_modifiers.contains(&buffer.modifier)
        {
            usage |= vk::ImageUsageFlags::TRANSFER_DST;
        }
        Self::new(
            gpu,
            vk::Extent2D { width, height },
            TEXTURE_FORMAT,
            usage,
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

pub(super) struct Upload {
    pub buffer: Buffer,
    pub areas: Region,
    pub written: usize,
}

impl Upload {
    pub(super) fn stage(
        gpu: &Rc<Vulkan>,
        spare: Option<Buffer>,
        areas: Region,
        fill: impl for<'a> FnOnce(&[[u32; 4]], &'a mut [MaybeUninit<u8>]) -> Result<&'a mut [u8]>,
    ) -> Result<Self> {
        let written = areas.byte_len();
        let mut buffer = match spare.filter(|b| b.capacity >= written) {
            Some(buffer) => buffer,
            None => Buffer::new(gpu, written, vk::BufferUsageFlags::TRANSFER_SRC)?,
        };
        buffer.len = written;
        buffer.write(0, written, |dst| fill(&areas.0, dst))?;
        Ok(Self {
            buffer,
            areas,
            written,
        })
    }

    // Preserve the packed offsets of unsubmitted pixels. A partial overlap
    // or a full list requires packing the merged region again.
    fn patch(&self, damage: &Region) -> Option<(usize, usize)> {
        let [rect] = damage.0.as_slice() else {
            return None;
        };
        let len = Area(*rect).pixels() as usize * 4;
        let mut offset = 0;
        for area in self.areas.iter() {
            if area.0 == *rect {
                return Some((offset, len));
            }
            if area.intersects(Area(*rect)) {
                return None;
            }
            offset += area.pixels() as usize * 4;
        }
        if self.areas.0.len() == COPY_RECTS || offset + len > self.buffer.capacity {
            return None;
        }
        Some((offset, len))
    }
}

impl Renderer {
    pub(super) fn stage_damage(
        &self,
        pending: &mut Option<Upload>,
        damage: &Region,
        fill: impl for<'a> FnOnce(&[[u32; 4]], &'a mut [MaybeUninit<u8>]) -> Result<&'a mut [u8]>,
    ) -> Result<()> {
        if let Some(upload) = pending
            && let Some((offset, len)) = upload.patch(damage)
        {
            upload
                .buffer
                .write(offset, len, |dst| fill(&damage.0, dst))?;
            if offset == upload.buffer.len {
                upload.areas.0.extend_from_slice(&damage.0);
                upload.buffer.len += len;
            }
            upload.written = len;
        } else {
            let mut areas = damage.clone();
            if let Some(old) = pending {
                areas.extend_copy(&old.areas.0);
            }
            let upload = Upload::stage(&self.vulkan, self.spare_staging.take(), areas, fill)?;
            self.recycle_upload(pending.replace(upload));
        }
        Ok(())
    }
}

pub(super) struct Buffer {
    pub handle: vk::Buffer,
    memory: Allocation,
    // Vulkan buffer size. Only the first len bytes belong to the current transfer.
    capacity: usize,
    pub(super) len: usize,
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
            capacity: len,
            len,
        };
        buffer.memory.allocate(
            unsafe { device.get_buffer_memory_requirements(buffer.handle) },
            vk::MemoryPropertyFlags::HOST_VISIBLE,
            vk::MemoryDedicatedAllocateInfo::default().buffer(buffer.handle),
            None,
        )?;
        unsafe { device.bind_buffer_memory(buffer.handle, buffer.memory.handle, 0)? };
        Ok(buffer)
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

    pub fn allocation_size(&self) -> u64 {
        self.memory.bytes
    }

    fn write(
        &mut self,
        offset: usize,
        len: usize,
        fill: impl FnOnce(&mut [MaybeUninit<u8>]) -> Result<&mut [u8]>,
    ) -> Result<()> {
        let data = self.map()?;
        let gpu = &self.memory.gpu;
        let device = &gpu.device;
        let result: Result<()> = (|| {
            let mapped: &mut [MaybeUninit<u8>] =
                unsafe { slice::from_raw_parts_mut(data.cast(), self.capacity) };
            let dest = &mut mapped[offset..offset + len];
            let start = dest.as_ptr().cast::<u8>();
            let written = fill(dest)?;
            if written.as_ptr() != start || written.len() != len {
                return Err("incomplete texture staging write".into());
            }
            if !self.memory.coherent {
                let atom = gpu.limits.non_coherent_atom_size;
                let start = offset as u64 / atom * atom;
                let end = ((offset + len) as u64)
                    .next_multiple_of(atom)
                    .min(self.memory.bytes);
                let range = self.range().offset(start).size(end - start);
                unsafe { device.flush_mapped_memory_ranges(&[range])? };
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
