use std::{
    cell::Cell,
    ffi::CStr,
    mem::size_of,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    rc::Rc,
};

use ash::{Entry, vk};
use nix::libc::{dev_t, major, makedev, minor};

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

pub(super) struct Instance {
    _entry: Entry,
    pub raw: ash::Instance,
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe { self.raw.destroy_instance(None) };
    }
}

pub fn drm_sysfs(id: dev_t) -> std::path::PathBuf {
    format!("/sys/dev/char/{}:{}", major(id), minor(id)).into()
}

// A final tie-breaker. Memory capacity does not predict rendering speed.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum GpuClass {
    Discrete,
    Integrated,
    Virtual,
    Other,
    Cpu,
}

/// A render-capable Vulkan physical device. No KMS or logical device is open yet.
#[derive(Clone)]
pub struct Gpu {
    instance: Rc<Instance>,
    physical: vk::PhysicalDevice,
    name: String,
    class: GpuClass,
    boot_vga: bool,
    memory: vk::PhysicalDeviceMemoryProperties,
    primary: Option<dev_t>,
    render: Option<(u32, u32)>,
    queue_family: u32,
    timestamp_bits: u32,
    can_import: bool,
    sync_fd: bool,
    limits: vk::PhysicalDeviceLimits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanoutUsage {
    Direct,
    Readable,
    Copy,
}

impl ScanoutUsage {
    pub(super) fn image(self) -> (vk::Format, vk::ImageUsageFlags, vk::FormatFeatureFlags) {
        use vk::{FormatFeatureFlags as Feature, ImageUsageFlags as Usage};
        let attachment = Feature::COLOR_ATTACHMENT | Feature::COLOR_ATTACHMENT_BLEND;
        match self {
            Self::Direct => (COLOR_FORMAT, Usage::COLOR_ATTACHMENT, attachment),
            Self::Readable => (
                COLOR_FORMAT,
                Usage::COLOR_ATTACHMENT | Usage::TRANSFER_SRC,
                attachment | Feature::TRANSFER_SRC,
            ),
            Self::Copy => (TEXTURE_FORMAT, Usage::TRANSFER_DST, Feature::TRANSFER_DST),
        }
    }
}

pub(super) struct Scanout {
    pub format: u32,
    pub modifiers: Vec<u64>,
    pub usage: ScanoutUsage,
}

pub(super) struct Vulkan {
    pub semaphore_fd: Option<ash::khr::external_semaphore_fd::Device>,
    pub command_usage: vk::CommandBufferUsageFlags,
    pub instance: Rc<Instance>,
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub queue_family: u32,
    pub timestamp_bits: u32,
    pub display: Option<Gpu>,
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

impl Gpu {
    pub fn enumerate(node: Option<&Path>) -> Result<Vec<Self>> {
        let requested = node
            .map(|path| -> Result<_> {
                let info = path
                    .metadata()
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                if !info.file_type().is_char_device() {
                    return Err(format!("{} is not a DRM node", path.display()).into());
                }
                Ok(info.rdev())
            })
            .transpose()?;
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
        let owner = Rc::new(Instance {
            _entry: entry,
            raw: instance,
        });
        let mut devices = Vec::new();
        for gpu in unsafe { owner.raw.enumerate_physical_devices()? } {
            if let Some(candidate) = Self::inspect(&owner, gpu, requested)? {
                devices.push(candidate);
            }
        }
        if devices.is_empty() {
            let target = node.map_or(String::new(), |p| format!(" matching {}", p.display()));
            return Err(format!("no compatible Vulkan 1.3 graphics device{target} (Dynamic Rendering, Synchronization2 and BGRA sampling required)").into());
        }
        devices.sort_by_key(|gpu| {
            (
                !gpu.boot_vga,
                gpu.class,
                gpu.primary
                    .or_else(|| gpu.render_node())
                    .unwrap_or(dev_t::MAX),
            )
        });
        Ok(devices)
    }

    fn inspect(
        owner: &Rc<Instance>,
        gpu: vk::PhysicalDevice,
        requested: Option<dev_t>,
    ) -> Result<Option<Self>> {
        let instance = &owner.raw;
        let extensions = unsafe { instance.enumerate_device_extension_properties(gpu)? };
        let supported = |name: &CStr| {
            extensions
                .iter()
                .any(|ext| ext.extension_name_as_c_str() == Ok(name))
        };
        let can_import = IMPORT_EXTENSIONS.iter().all(|ext| supported(ext));
        let mut node = vk::PhysicalDeviceDrmPropertiesEXT::default();
        let mut properties = vk::PhysicalDeviceProperties2::default();
        if supported(ash::ext::physical_device_drm::NAME) {
            properties = properties.push_next(&mut node);
        }
        unsafe { instance.get_physical_device_properties2(gpu, &mut properties) };
        let props = properties.properties;
        let render_device = (node.has_render != vk::FALSE)
            .then_some((node.render_major as u32, node.render_minor as u32));
        let primary = (node.has_primary != vk::FALSE)
            .then(|| makedev(node.primary_major as u32, node.primary_minor as u32));
        if let Some(id) = requested
            && primary != Some(id)
            && render_device.map(|(a, b)| makedev(a, b)) != Some(id)
        {
            return Ok(None);
        }
        if props.api_version < vk::API_VERSION_1_3 {
            return Ok(None);
        }
        let mut vk13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut vk13);
        unsafe { instance.get_physical_device_features2(gpu, &mut features) };
        let limits = props.limits;
        let texture =
            unsafe { instance.get_physical_device_format_properties(gpu, TEXTURE_FORMAT) };
        if vk13.dynamic_rendering == vk::FALSE
            || vk13.synchronization2 == vk::FALSE
            || limits.max_push_constants_size < size_of::<PushConstants>() as u32
            || limits.max_per_stage_descriptor_sampled_images < 1
            || limits.max_per_stage_descriptor_samplers < 1
            || limits.max_descriptor_set_sampled_images < 1
            || limits.max_descriptor_set_samplers < 1
            || !texture
                .optimal_tiling_features
                .contains(sampled_features() | vk::FormatFeatureFlags::TRANSFER_DST)
        {
            return Ok(None);
        }
        let queues = unsafe { instance.get_physical_device_queue_family_properties(gpu) };
        let Some(queue_family) = queues
            .iter()
            .position(|queue| queue.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        else {
            return Ok(None);
        };
        let memory = unsafe { instance.get_physical_device_memory_properties(gpu) };
        let class = match props.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => GpuClass::Discrete,
            vk::PhysicalDeviceType::INTEGRATED_GPU => GpuClass::Integrated,
            vk::PhysicalDeviceType::VIRTUAL_GPU => GpuClass::Virtual,
            vk::PhysicalDeviceType::CPU => GpuClass::Cpu,
            _ => GpuClass::Other,
        };
        let boot_vga = primary
            .or_else(|| render_device.map(|(a, b)| makedev(a, b)))
            .and_then(|id| std::fs::read_to_string(drm_sysfs(id).join("device/boot_vga")).ok())
            .is_some_and(|s| s.trim() == "1");
        Ok(Some(Self {
            boot_vga,
            class,
            memory,
            instance: owner.clone(),
            physical: gpu,
            name: props.device_name_as_c_str()?.to_string_lossy().into_owned(),
            primary,
            render: render_device,
            queue_family: queue_family as u32,
            timestamp_bits: queues[queue_family].timestamp_valid_bits,
            can_import,
            sync_fd: can_import
                && supported(EXTERNAL_SEMAPHORE_FD)
                && sync_fd_supported(instance, gpu),
            limits,
        }))
    }

    pub fn description(&self) -> String {
        let mut label = format!("{:?}", self.class);
        if self.class == GpuClass::Discrete {
            let bytes: u64 = self.memory.memory_heaps[..self.memory.memory_heap_count as usize]
                .iter()
                .filter(|h| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
                .map(|h| h.size)
                .sum();
            label.push_str(&format!(" ({} MiB)", bytes >> 20));
        }
        if self.boot_vga {
            label.push_str(" · Boot VGA");
        }
        label
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn primary(&self) -> Option<dev_t> {
        self.primary
    }

    pub fn render_node(&self) -> Option<dev_t> {
        self.render.map(|(a, b)| makedev(a, b))
    }

    pub fn supports_dmabuf_import(&self) -> bool {
        self.can_import
    }

    fn fits(&self, extent: vk::Extent2D) -> bool {
        let limits = &self.limits;
        limits.max_image_dimension2_d >= extent.width.max(extent.height)
            && limits.max_viewport_dimensions[0].min(limits.max_framebuffer_width) >= extent.width
            && limits.max_viewport_dimensions[1].min(limits.max_framebuffer_height) >= extent.height
    }

    fn supports_intermediate(&self) -> bool {
        let (format, _, features) = ScanoutUsage::Readable.image();
        let properties = unsafe {
            self.instance
                .raw
                .get_physical_device_format_properties(self.physical, format)
        };
        properties.optimal_tiling_features.contains(features)
    }

    pub(super) fn offscreen(node: Option<&Path>, extent: vk::Extent2D) -> Result<Rc<Vulkan>> {
        for gpu in Self::enumerate(node)? {
            if gpu.fits(extent) && gpu.supports_intermediate() {
                return gpu.open(false);
            }
        }
        Err("no compatible Vulkan device for the requested offscreen extent and BGRA format".into())
    }

    pub(super) fn scanout(
        &self,
        extent: vk::Extent2D,
        format: u32,
        modifiers: &[u64],
        mut usage: ScanoutUsage,
    ) -> Result<Scanout> {
        if !self.can_import || !self.fits(extent) {
            return Err("GPU cannot import a scanout image of this size".into());
        }
        let instance = &self.instance.raw;
        let gpu = self.physical;
        if usage == ScanoutUsage::Copy && !self.supports_intermediate() {
            return Err("GPU cannot copy from a private sRGB attachment".into());
        }
        let common = importable_modifiers(instance, gpu, Usage::Scanout(modifiers, extent, usage))?;
        if common.is_empty() {
            return Err(format!(
                "no common single-plane {usage:?} modifier for DRM {:#x} {}x{}",
                format, extent.width, extent.height
            )
            .into());
        }
        // Enable blur without narrowing the list of direct-rendering modifiers.
        if usage == ScanoutUsage::Direct {
            let readable = importable_modifiers(
                instance,
                gpu,
                Usage::Scanout(&common, extent, ScanoutUsage::Readable),
            )?;
            if common.iter().all(|m| readable.contains(m)) {
                usage = ScanoutUsage::Readable;
            }
        }
        Ok(Scanout {
            format,
            usage,
            modifiers: common,
        })
    }

    pub(super) fn open(&self, display: bool) -> Result<Rc<Vulkan>> {
        let instance = &self.instance.raw;
        let gpu = self.physical;
        let queue_family = self.queue_family;
        let mut import_formats = Vec::new();
        let mut capture_modifiers = Vec::new();
        if self.sync_fd {
            capture_modifiers = importable_modifiers(instance, gpu, Usage::Capture)?;
            for modifier in importable_modifiers(instance, gpu, Usage::Sample)? {
                import_formats.push((DRM_FORMAT_ARGB8888, modifier));
                import_formats.push((DRM_FORMAT_XRGB8888, modifier));
            }
        }
        capture_modifiers.retain(|&m| import_formats.contains(&(DRM_FORMAT_XRGB8888, m)));
        let queue_info = vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&[1.0]);
        let mut features = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let mut extensions = Vec::new();
        if display || !import_formats.is_empty() {
            extensions.extend(IMPORT_EXTENSIONS.iter().map(|name| name.as_ptr()));
        }
        if !import_formats.is_empty() {
            extensions.push(EXTERNAL_SEMAPHORE_FD.as_ptr());
        }
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(std::slice::from_ref(&queue_info))
            .enabled_extension_names(&extensions)
            .push_next(&mut features);
        let device = unsafe { instance.create_device(gpu, &info, None)? };
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
        let mut vk11 = vk::PhysicalDeviceVulkan11Properties::default();
        let mut driver = vk::PhysicalDeviceDriverProperties::default();
        let mut props = vk::PhysicalDeviceProperties2::default()
            .push_next(&mut vk11)
            .push_next(&mut driver);
        unsafe { instance.get_physical_device_properties2(gpu, &mut props) };
        let props = props.properties;
        eprintln!(
            "Axial Vulkan: {} vendor={:#06x} device={:#06x} driver={:#x} render={:?}",
            self.name, props.vendor_id, props.device_id, props.driver_version, self.render
        );
        log::info!(target: "axial.startup", "Vulkan: {} PCI {:04x}:{:04x} API {}.{}.{} driver={} {} ({:#x}) render={:?}",
            self.name, props.vendor_id, props.device_id, vk::api_version_major(props.api_version),
            vk::api_version_minor(props.api_version), vk::api_version_patch(props.api_version),
            driver.driver_name_as_c_str().unwrap_or_default().to_string_lossy(),
            driver.driver_info_as_c_str().unwrap_or_default().to_string_lossy(),
            props.driver_version, self.render);
        let command_usage = if driver.driver_id == vk::DriverId::NVIDIA_PROPRIETARY {
            // Odd NVIDIA workaround: SIMULTANEOUS_USE may disable a driver optimization
            // that makes vkResetCommandBuffer expensive. On an RTX 4070 SUPER (620.85.02),
            // it cut mean reset CPU time from 71 to 2.5 µs while scrolling at 4K/165 Hz.
            // We still wait for the fence before reusing the buffer.
            vk::CommandBufferUsageFlags::SIMULTANEOUS_USE
        } else {
            vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT
        };
        Ok(Rc::new(Vulkan {
            command_usage,
            semaphore_fd: (!import_formats.is_empty())
                .then(|| ash::khr::external_semaphore_fd::Device::new(instance, &device)),
            instance: self.instance.clone(),
            device,
            queue,
            queue_family,
            timestamp_bits: self.timestamp_bits,
            display: display.then(|| self.clone()),
            import_formats,
            capture_modifiers,
            render_device: self.render,
            limits: props.limits,
            memory: self.memory,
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
        }
    }
}

fn sampled_features() -> vk::FormatFeatureFlags {
    vk::FormatFeatureFlags::SAMPLED_IMAGE | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR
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
    Scanout(&'a [u64], vk::Extent2D, ScanoutUsage),
}

fn importable_modifiers(
    instance: &ash::Instance,
    gpu: vk::PhysicalDevice,
    kind: Usage<'_>,
) -> Result<Vec<u64>> {
    let (format, usage, features) = match kind {
        Usage::Scanout(_, _, mode) => mode.image(),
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
            || matches!(kind, Usage::Scanout(modifiers, _, _) if !modifiers.contains(&modifier.drm_format_modifier))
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
        if !matches!(kind, Usage::Scanout(_, extent, _) if max.width < extent.width || max.height < extent.height)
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
