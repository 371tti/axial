use std::{cell::Cell, ffi::CStr, mem::size_of, rc::Rc};

use ash::{Entry, vk};

use super::{COLOR_FORMAT, DMA_BUF, PushConstants, Result, TEXTURE_FORMAT};

const DRM_EXTENSIONS: [&CStr; 5] = [
    ash::ext::physical_device_drm::NAME,
    ash::khr::external_memory_fd::NAME,
    ash::ext::external_memory_dma_buf::NAME,
    ash::ext::image_drm_format_modifier::NAME,
    ash::ext::queue_family_foreign::NAME,
];

pub(super) struct DrmDevice<'a> {
    pub major: i64,
    pub minor: i64,
    pub format: u32,
    pub modifiers: &'a [u64],
}

pub(super) struct Scanout {
    pub format: u32,
    pub modifiers: Vec<u64>,
}

pub(super) struct Vulkan {
    _entry: Entry,
    pub instance: ash::Instance,
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub queue_family: u32,
    pub scanout: Option<Scanout>,
    pub limits: vk::PhysicalDeviceLimits,
    pub memory: vk::PhysicalDeviceMemoryProperties,
    pub max_allocation_size: u64,
    // All dedicated allocations, including current, pending and in-flight textures.
    pub allocations: Cell<u32>,
    pub allocated_bytes: Cell<u64>,
}

impl Vulkan {
    pub fn new(drm: Option<DrmDevice<'_>>, extent: vk::Extent2D) -> Result<Rc<Self>> {
        let entry = unsafe { Entry::load()? };
        let app = vk::ApplicationInfo::default()
            .application_name(c"Axial Renderer")
            .api_version(vk::API_VERSION_1_3);
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&app),
                None,
            )?
        };
        let selected = select(&instance, drm.as_ref(), extent);
        let (physical, queue_family, scanout) = match selected {
            Ok(selected) => selected,
            Err(error) => {
                unsafe { instance.destroy_instance(None) };
                return Err(error);
            }
        };
        let queue_info = vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&[1.0]);
        let mut features = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let extensions = DRM_EXTENSIONS.map(CStr::as_ptr);
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(std::slice::from_ref(&queue_info))
            .enabled_extension_names(if scanout.is_some() { &extensions } else { &[] })
            .push_next(&mut features);
        let device = match unsafe { instance.create_device(physical, &info, None) } {
            Ok(device) => device,
            Err(error) => {
                unsafe { instance.destroy_instance(None) };
                return Err(error.into());
            }
        };
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
        let mut vk11 = vk::PhysicalDeviceVulkan11Properties::default();
        let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut vk11);
        unsafe { instance.get_physical_device_properties2(physical, &mut props) };
        let memory = unsafe { instance.get_physical_device_memory_properties(physical) };
        Ok(Rc::new(Self {
            _entry: entry,
            instance,
            device,
            queue,
            queue_family,
            scanout,
            limits: props.properties.limits,
            memory,
            max_allocation_size: vk11.max_memory_allocation_size,
            allocations: Cell::new(0),
            allocated_bytes: Cell::new(0),
        }))
    }
}

impl Drop for Vulkan {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

fn select(
    instance: &ash::Instance,
    drm: Option<&DrmDevice<'_>>,
    extent: vk::Extent2D,
) -> Result<(vk::PhysicalDevice, u32, Option<Scanout>)> {
    for gpu in unsafe { instance.enumerate_physical_devices()? } {
        if let Some(drm) = drm {
            let extensions = unsafe { instance.enumerate_device_extension_properties(gpu)? };
            let supported = |name: &CStr| {
                extensions
                    .iter()
                    .any(|ext| ext.extension_name_as_c_str() == Ok(name))
            };
            if !supported(ash::ext::physical_device_drm::NAME) {
                continue;
            }
            let mut node = vk::PhysicalDeviceDrmPropertiesEXT::default();
            let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut node);
            unsafe { instance.get_physical_device_properties2(gpu, &mut props) };
            if node.has_primary == vk::FALSE
                || (node.primary_major, node.primary_minor) != (drm.major, drm.minor)
            {
                continue;
            }
            if let Some(missing) = DRM_EXTENSIONS.iter().find(|ext| !supported(ext)) {
                return Err(format!("DRM device lacks Vulkan extension {missing:?}").into());
            }
        }
        let props = unsafe { instance.get_physical_device_properties(gpu) };
        if props.api_version < vk::API_VERSION_1_3 {
            continue;
        }
        let mut vk13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut vk13);
        unsafe { instance.get_physical_device_features2(gpu, &mut features) };
        let limits = props.limits;
        let format_features = |format| unsafe {
            instance
                .get_physical_device_format_properties(gpu, format)
                .optimal_tiling_features
        };
        if vk13.dynamic_rendering == vk::FALSE
            || vk13.synchronization2 == vk::FALSE
            || limits.max_push_constants_size < size_of::<PushConstants>() as u32
            || limits.max_per_stage_descriptor_sampled_images < 1
            || limits.max_per_stage_descriptor_samplers < 1
            || limits.max_descriptor_set_sampled_images < 1
            || limits.max_descriptor_set_samplers < 1
            || limits.max_image_dimension2_d < extent.width.max(extent.height)
            || limits.max_viewport_dimensions[0].min(limits.max_framebuffer_width) < extent.width
            || limits.max_viewport_dimensions[1].min(limits.max_framebuffer_height) < extent.height
            || !format_features(TEXTURE_FORMAT).contains(
                vk::FormatFeatureFlags::SAMPLED_IMAGE | vk::FormatFeatureFlags::TRANSFER_DST,
            )
        {
            continue;
        }
        let queues = unsafe { instance.get_physical_device_queue_family_properties(gpu) };
        let Some(queue_family) = queues
            .iter()
            .position(|queue| queue.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        else {
            continue;
        };
        let scanout = if let Some(drm) = drm {
            let modifiers = exportable_modifiers(instance, gpu, extent, drm.modifiers)?;
            if modifiers.is_empty() {
                return Err(format!(
                    "no common single-plane sRGB render/export modifier for DRM {:#x} {}x{}",
                    drm.format, extent.width, extent.height
                )
                .into());
            }
            Some(Scanout {
                format: drm.format,
                modifiers,
            })
        } else {
            if !format_features(COLOR_FORMAT)
                .contains(attachment_features() | vk::FormatFeatureFlags::TRANSFER_SRC)
            {
                continue;
            }
            None
        };
        return Ok((gpu, queue_family as u32, scanout));
    }
    Err("no suitable Vulkan 1.3 graphics device matching requested output, extent, Dynamic Rendering, Synchronization2 and BGRA formats".into())
}

fn attachment_features() -> vk::FormatFeatureFlags {
    vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND
}

fn exportable_modifiers(
    instance: &ash::Instance,
    gpu: vk::PhysicalDevice,
    extent: vk::Extent2D,
    kms: &[u64],
) -> Result<Vec<u64>> {
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
    let mut properties = vk::FormatProperties2::default().push_next(&mut list);
    unsafe { instance.get_physical_device_format_properties2(gpu, COLOR_FORMAT, &mut properties) };
    let mut supported = vec![
        vk::DrmFormatModifierPropertiesEXT::default();
        list.drm_format_modifier_count as usize
    ];
    list = list.drm_format_modifier_properties(&mut supported);
    let mut properties = vk::FormatProperties2::default().push_next(&mut list);
    unsafe { instance.get_physical_device_format_properties2(gpu, COLOR_FORMAT, &mut properties) };

    let mut common = Vec::new();
    for modifier in supported {
        if modifier.drm_format_modifier_plane_count != 1
            || !modifier
                .drm_format_modifier_tiling_features
                .contains(attachment_features())
            || !kms.contains(&modifier.drm_format_modifier)
        {
            continue;
        }
        let mut external =
            vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(DMA_BUF);
        let mut drm = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
            .drm_format_modifier(modifier.drm_format_modifier)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let info = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(COLOR_FORMAT)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .push_next(&mut external)
            .push_next(&mut drm);
        let mut external_properties = vk::ExternalImageFormatProperties::default();
        let mut image = vk::ImageFormatProperties2::default().push_next(&mut external_properties);
        match unsafe {
            instance.get_physical_device_image_format_properties2(gpu, &info, &mut image)
        } {
            Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => continue,
            Err(error) => return Err(error.into()),
            Ok(()) => {}
        }
        let max = image.image_format_properties.max_extent;
        let memory = external_properties.external_memory_properties;
        if max.width >= extent.width
            && max.height >= extent.height
            && memory
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
            && memory.compatible_handle_types.contains(DMA_BUF)
        {
            common.push(modifier.drm_format_modifier);
        }
    }
    Ok(common)
}
