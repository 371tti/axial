use std::{
    io,
    os::fd::{FromRawFd, IntoRawFd, OwnedFd},
};

use ash::vk;
use wgpu::hal::{api::Vulkan, vulkan};
use wgpu::{Buffer, BufferDescriptor, BufferUsages};

use vidr::vulkan::VulkanDevice;

fn io_error(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

/// Imports a dedicated Vulkan buffer exported by another process on the same GPU.
pub fn import(
    device: &VulkanDevice,
    fd: OwnedFd,
    len: usize,
    allocation_size: u64,
    memory_type: u32,
    uuid: u128,
) -> io::Result<Buffer> {
    if len == 0 || allocation_size < len as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid shared buffer size",
        ));
    }
    let wgpu_device = device.client().wgpu_device();
    let hal = unsafe { wgpu_device.as_hal::<Vulkan>() }
        .ok_or_else(|| io::Error::other("wgpu is not using Vulkan"))?;
    let raw = hal.raw_device();
    let instance = hal.shared_instance().raw_instance();
    let physical = hal.raw_physical_device();

    let mut id = vk::PhysicalDeviceIDProperties::default();
    let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
    unsafe { instance.get_physical_device_properties2(physical, &mut properties) };
    if u128::from_be_bytes(id.device_uuid) != uuid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "shared buffer GPU UUID does not match",
        ));
    }
    let memory_properties = unsafe { instance.get_physical_device_memory_properties(physical) };
    if memory_type >= memory_properties.memory_type_count {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid shared buffer memory type",
        ));
    }

    let mut external = vk::ExternalMemoryBufferCreateInfo::default()
        .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
    let create_info = vk::BufferCreateInfo::default()
        .size(len as u64)
        .usage(vk::BufferUsageFlags::TRANSFER_DST | vk::BufferUsageFlags::STORAGE_BUFFER)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .push_next(&mut external);
    let buffer = unsafe { raw.create_buffer(&create_info, None) }.map_err(io_error)?;
    let requirements = unsafe { raw.get_buffer_memory_requirements(buffer) };
    if requirements.size > allocation_size
        || requirements.memory_type_bits & (1 << memory_type) == 0
    {
        unsafe { raw.destroy_buffer(buffer, None) };
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "exported allocation is incompatible with imported buffer",
        ));
    }

    let raw_fd = fd.into_raw_fd();
    let mut import_info = vk::ImportMemoryFdInfoKHR::default()
        .handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD)
        .fd(raw_fd);
    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(buffer);
    let allocate_info = vk::MemoryAllocateInfo::default()
        .allocation_size(allocation_size)
        .memory_type_index(memory_type)
        .push_next(&mut import_info)
        .push_next(&mut dedicated);
    let memory = match unsafe { raw.allocate_memory(&allocate_info, None) } {
        Ok(memory) => memory,
        Err(error) => {
            // Vulkan consumes the FD only when allocation succeeds.
            drop(unsafe { OwnedFd::from_raw_fd(raw_fd) });
            unsafe { raw.destroy_buffer(buffer, None) };
            return Err(io_error(error));
        }
    };
    if let Err(error) = unsafe { raw.bind_buffer_memory(buffer, memory, 0) } {
        unsafe {
            raw.free_memory(memory, None);
            raw.destroy_buffer(buffer, None);
        }
        return Err(io_error(error));
    }
    let hal_buffer = unsafe { vulkan::Buffer::from_raw_managed(buffer, memory, 0, len as u64) };
    drop(hal);
    let desc = BufferDescriptor {
        label: Some("Axial shared viewport"),
        size: len as u64,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    };
    Ok(unsafe { wgpu_device.create_buffer_from_hal::<Vulkan>(hal_buffer, &desc) })
}

/// Transfers a shared buffer between the external process and wgpu's queue family.
pub fn ownership(device: &VulkanDevice, buffer: &Buffer, acquire: bool) -> io::Result<()> {
    let wgpu_device = device.client().wgpu_device();
    let hal = unsafe { wgpu_device.as_hal::<Vulkan>() }
        .ok_or_else(|| io::Error::other("wgpu is not using Vulkan"))?;
    let family = hal.queue_family_index();
    let raw = hal.raw_device();
    let mut encoder = wgpu_device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Axial shared buffer ownership"),
    });
    let recorded = unsafe {
        encoder.as_hal_mut::<Vulkan, _, _>(|hal_encoder| {
            let Some(encoder) = hal_encoder else {
                return Err(io::Error::other("wgpu command encoder is not Vulkan"));
            };
            let raw_buffer = buffer
                .as_hal::<Vulkan>()
                .map(|b| b.raw_handle())
                .ok_or_else(|| io::Error::other("shared buffer is not Vulkan"))?;
            let (src_family, dst_family, src_stage, src_access, dst_stage, dst_access) = if acquire
            {
                (
                    vk::QUEUE_FAMILY_EXTERNAL,
                    family,
                    vk::PipelineStageFlags2::NONE,
                    vk::AccessFlags2::NONE,
                    vk::PipelineStageFlags2::COMPUTE_SHADER,
                    vk::AccessFlags2::SHADER_STORAGE_READ,
                )
            } else {
                (
                    family,
                    vk::QUEUE_FAMILY_EXTERNAL,
                    vk::PipelineStageFlags2::COMPUTE_SHADER,
                    vk::AccessFlags2::SHADER_STORAGE_READ,
                    vk::PipelineStageFlags2::NONE,
                    vk::AccessFlags2::NONE,
                )
            };
            let barrier = vk::BufferMemoryBarrier2::default()
                .src_stage_mask(src_stage)
                .src_access_mask(src_access)
                .dst_stage_mask(dst_stage)
                .dst_access_mask(dst_access)
                .src_queue_family_index(src_family)
                .dst_queue_family_index(dst_family)
                .buffer(raw_buffer)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            let dependency = vk::DependencyInfo::default()
                .buffer_memory_barriers(std::slice::from_ref(&barrier));
            // The raw command buffer belongs to this open wgpu encoder.
            raw.cmd_pipeline_barrier2(encoder.raw_handle(), &dependency);
            Ok::<_, io::Error>(())
        })
    };
    drop(hal);
    recorded?;
    device.client().wgpu_queue().submit([encoder.finish()]);
    Ok(())
}
