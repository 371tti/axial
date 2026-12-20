use std::{cell::Cell, ffi::CStr, mem::size_of, rc::Rc};

use ash::{Entry, vk};

use super::{
    COLOR_FORMAT, DMA_BUF, DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888, PushConstants, Result,
    TEXTURE_FORMAT,
};

const IMPORT_EXTENSIONS: [&CStr; 4] = [
    ash::khr::external_memory_fd::NAME,
    ash::ext::external_memory_dma_buf::NAME,
    ash::ext::image_drm_format_modifier::NAME,
    ash::ext::queue_family_foreign::NAME,
];
const EXTERNAL_SEMAPHORE_FD: &CStr = ash::khr::external_semaphore_fd::NAME;
pub(super) enum Target<'a> {
    Scanout(DrmDevice<'a>),
    Offscreen(Option<(u32, u32)>),
}

pub(super) struct DrmDevice<'a> {
    pub major: i64,
    pub minor: i64,
    pub format: u32,
    pub modifiers: &'a [u64],
    pub capture: bool,
}

pub(super) struct Scanout {
    pub format: u32,
    pub modifiers: Vec<u64>,
    pub capture: bool,
}

pub(super) struct Vulkan {
    _entry: Entry,
    pub instance: ash::Instance,
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub queue_family: u32,
    pub timestamp_bits: u32,
    pub scanout: Option<Scanout>,
    pub import_formats: Vec<(u32, u64)>,
    pub capture_modifiers: Vec<u64>,
    pub render_device: Option<(u32, u32)>,
    pub limits: vk::PhysicalDeviceLimits,
    pub memory: vk::PhysicalDeviceMemoryProperties,
    pub max_allocation_size: u64,
    // All dedicated allocations, including current, pending and in-flight textures.
    pub allocations: Cell<u32>,
    pub owned_bytes: Cell<u64>,
    pub imported_bytes: [Cell<u64>; vk::MAX_MEMORY_HEAPS],
}

impl Vulkan {
    pub fn new(target: Target<'_>, extent: vk::Extent2D) -> Result<Rc<Self>> {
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
        let selected = select(&instance, &target, extent);
        let Selected {
            physical,
            queue_family,
            timestamp_bits,
            scanout,
            import_formats,
            capture_modifiers,
            render_device,
        } = match selected {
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
        let mut extensions = Vec::new();
        if scanout.is_some() || !import_formats.is_empty() {
            extensions.extend(IMPORT_EXTENSIONS.iter().map(|name| name.as_ptr()));
        }
        if !import_formats.is_empty() {
            extensions.push(EXTERNAL_SEMAPHORE_FD.as_ptr());
        }
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(std::slice::from_ref(&queue_info))
            .enabled_extension_names(&extensions)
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
            timestamp_bits,
            scanout,
            import_formats,
            capture_modifiers,
            render_device,
            limits: props.properties.limits,
            memory,
            max_allocation_size: vk11.max_memory_allocation_size,
            allocations: Cell::new(0),
            owned_bytes: Cell::new(0),
            imported_bytes: Default::default(),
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

struct Selected {
    physical: vk::PhysicalDevice,
    queue_family: u32,
    timestamp_bits: u32,
    scanout: Option<Scanout>,
    import_formats: Vec<(u32, u64)>,
    capture_modifiers: Vec<u64>,
    render_device: Option<(u32, u32)>,
}

fn select(instance: &ash::Instance, target: &Target<'_>, extent: vk::Extent2D) -> Result<Selected> {
    for gpu in unsafe { instance.enumerate_physical_devices()? } {
        let extensions = unsafe { instance.enumerate_device_extension_properties(gpu)? };
        let supported = |name: &CStr| {
            extensions
                .iter()
                .any(|ext| ext.extension_name_as_c_str() == Ok(name))
        };
        let can_import = IMPORT_EXTENSIONS.iter().all(|ext| supported(ext));
        let mut node = vk::PhysicalDeviceDrmPropertiesEXT::default();
        if supported(ash::ext::physical_device_drm::NAME) {
            let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut node);
            unsafe { instance.get_physical_device_properties2(gpu, &mut props) };
        }
        let render_device = (node.has_render != vk::FALSE)
            .then_some((node.render_major as u32, node.render_minor as u32));
        let reason = match target {
            Target::Scanout(drm) => {
                if !can_import
                    || node.has_primary == vk::FALSE
                    || (node.primary_major, node.primary_minor) != (drm.major, drm.minor)
                {
                    continue;
                }
                "matches KMS card"
            }
            Target::Offscreen(Some(requested)) => {
                if render_device != Some(*requested) {
                    continue;
                }
                "requested render node"
            }
            Target::Offscreen(None) => "first compatible offscreen device",
        };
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
            || !format_features(TEXTURE_FORMAT)
                .contains(sampled_features() | vk::FormatFeatureFlags::TRANSFER_DST)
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
        let scanout = if let Target::Scanout(drm) = target {
            // Only advertise blur if scanout permits a GPU-side snapshot. Preserve
            // every otherwise usable modifier when screen capture wasn't requested.
            let modifiers = importable_modifiers(instance, gpu, Usage::Scanout(drm, extent))?;
            let capture = drm.capture || {
                let transfer = DrmDevice {
                    capture: true,
                    ..*drm
                };
                let readable =
                    importable_modifiers(instance, gpu, Usage::Scanout(&transfer, extent))?;
                modifiers.iter().all(|m| readable.contains(m))
            };
            if modifiers.is_empty() {
                return Err(format!(
                    "no common single-plane sRGB render/import modifier for DRM {:#x} {}x{}",
                    drm.format, extent.width, extent.height
                )
                .into());
            }
            Some(Scanout {
                format: drm.format,
                capture,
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
        let mut import_formats = Vec::new();
        let mut capture_modifiers = Vec::new();
        if can_import && supported(EXTERNAL_SEMAPHORE_FD) && sync_fd_supported(instance, gpu) {
            capture_modifiers = importable_modifiers(instance, gpu, Usage::Capture)?;
            for modifier in importable_modifiers(instance, gpu, Usage::Sample)? {
                import_formats.push((DRM_FORMAT_ARGB8888, modifier));
                import_formats.push((DRM_FORMAT_XRGB8888, modifier));
            }
        }
        capture_modifiers.retain(|&m| import_formats.contains(&(DRM_FORMAT_XRGB8888, m)));
        eprintln!(
            "Axial Vulkan: {} vendor={:#06x} device={:#06x} driver={:#x} render={render_device:?} ({reason})",
            props.device_name_as_c_str()?.to_string_lossy(),
            props.vendor_id,
            props.device_id,
            props.driver_version
        );
        return Ok(Selected {
            physical: gpu,
            queue_family: queue_family as u32,
            timestamp_bits: queues[queue_family].timestamp_valid_bits,
            scanout,
            import_formats,
            capture_modifiers,
            render_device,
        });
    }
    if let Target::Offscreen(Some((major, minor))) = target {
        return Err(format!("no compatible Vulkan GPU for DRM render node {major}:{minor}").into());
    }
    Err("no suitable Vulkan 1.3 graphics device matching requested output, extent, Dynamic Rendering, Synchronization2 and BGRA formats".into())
}

fn sampled_features() -> vk::FormatFeatureFlags {
    vk::FormatFeatureFlags::SAMPLED_IMAGE | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR
}

fn attachment_features() -> vk::FormatFeatureFlags {
    vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND
}

fn sync_fd_supported(instance: &ash::Instance, gpu: vk::PhysicalDevice) -> bool {
    let info = vk::PhysicalDeviceExternalSemaphoreInfo::default()
        .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
    let mut properties = vk::ExternalSemaphoreProperties::default();
    unsafe {
        instance.get_physical_device_external_semaphore_properties(gpu, &info, &mut properties)
    };
    properties
        .external_semaphore_features
        .contains(vk::ExternalSemaphoreFeatureFlags::IMPORTABLE)
}

#[derive(Clone, Copy)]
enum Usage<'a> {
    Sample,
    Capture,
    Scanout(&'a DrmDevice<'a>, vk::Extent2D),
}

fn importable_modifiers(
    instance: &ash::Instance,
    gpu: vk::PhysicalDevice,
    kind: Usage<'_>,
) -> Result<Vec<u64>> {
    let (format, usage, features) = match kind {
        Usage::Scanout(drm, _) => {
            let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
            let mut features = attachment_features();
            if drm.capture {
                usage |= vk::ImageUsageFlags::TRANSFER_SRC;
                features |= vk::FormatFeatureFlags::TRANSFER_SRC;
            }
            (COLOR_FORMAT, usage, features)
        }
        Usage::Sample => (
            TEXTURE_FORMAT,
            vk::ImageUsageFlags::SAMPLED,
            sampled_features(),
        ),
        Usage::Capture => (
            TEXTURE_FORMAT,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            sampled_features() | vk::FormatFeatureFlags::TRANSFER_DST,
        ),
    };
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
    let mut properties = vk::FormatProperties2::default().push_next(&mut list);
    unsafe { instance.get_physical_device_format_properties2(gpu, format, &mut properties) };
    let mut supported = vec![
        vk::DrmFormatModifierPropertiesEXT::default();
        list.drm_format_modifier_count as usize
    ];
    list = list.drm_format_modifier_properties(&mut supported);
    let mut properties = vk::FormatProperties2::default().push_next(&mut list);
    unsafe { instance.get_physical_device_format_properties2(gpu, format, &mut properties) };

    let mut common = Vec::new();
    for modifier in supported {
        if modifier.drm_format_modifier_plane_count != 1
            || !modifier
                .drm_format_modifier_tiling_features
                .contains(features)
            || matches!(kind, Usage::Scanout(drm, _) if !drm.modifiers.contains(&modifier.drm_format_modifier))
        {
            continue;
        }
        let mut external =
            vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(DMA_BUF);
        let mut drm = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
            .drm_format_modifier(modifier.drm_format_modifier)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let info = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(format)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(usage)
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
        if !matches!(kind, Usage::Scanout(_, extent) if max.width < extent.width || max.height < extent.height)
            && memory
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
            && memory.compatible_handle_types.contains(DMA_BUF)
        {
            common.push(modifier.drm_format_modifier);
        }
    }
    Ok(common)
}
