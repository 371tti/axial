use std::{
    cell::RefCell,
    error::Error,
    mem::size_of,
    os::fd::{FromRawFd, OwnedFd},
    rc::Rc,
    slice,
};

use ash::{Entry, vk, vk::Handle};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const COLOR_FORMAT: vk::Format = vk::Format::B8G8R8A8_SRGB;
const MAX_DRAW_ITEMS: usize = 4096;
const MAX_CUSTOM_SHADERS: usize = 64;
const DMA_BUF: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;
const DRM_FORMAT_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum TextureFormat {
    Argb8888Premultiplied = 0,
    Xrgb8888 = 1,
}

pub struct Texture {
    vulkan: Rc<Vulkan>,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    width: u32,
    height: u32,
    format: TextureFormat,
    staging: RefCell<Option<Staging>>,
}

pub type TextureRef = Rc<Texture>;

pub enum Content {
    Solid([f32; 4]),
    Texture(TextureRef),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ShaderId(usize);

impl ShaderId {
    pub const DEFAULT: Self = Self(0);

    /// The zero-based index returned from `WindowManager::shaders`.
    pub const fn custom(index: usize) -> Self {
        Self(index + 1)
    }
}

/// Trusted Slang stages compiled to SPIR-V. A custom vertex stage must stay inside `rect`.
/// The fragment returns linear-premultiplied RGBA; `viewportTime.z` and `parameters` are WM values.
#[derive(Clone, Copy)]
pub struct ShaderSource {
    pub vertex_spirv: Option<&'static [u8]>,
    pub fragment_spirv: &'static [u8],
}

pub const PULSE_SHADER: ShaderSource = ShaderSource {
    vertex_spirv: None,
    fragment_spirv: include_bytes!(concat!(env!("OUT_DIR"), "/pulse.spv")),
};

pub struct DrawItem {
    pub rect: [f32; 4],
    pub uv: [[f32; 2]; 4],
    pub content: Content,
    pub shader: ShaderId,
    pub parameters: [f32; 4],
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RenderTargetId(u8);

impl RenderTargetId {
    pub const FIRST: Self = Self(0);
    pub const SECOND: Self = Self(1);

    const fn index(self) -> usize {
        self.0 as usize
    }
}

pub struct RenderTargetInfo {
    pub fd: OwnedFd,
    pub size: [u32; 2],
    pub format: u32,
    pub modifier: u64,
    pub pitch: u32,
    pub offset: u32,
}

#[repr(C)]
struct PushConstants {
    rect: [f32; 4],
    uv01: [f32; 4],
    uv23: [f32; 4],
    color: [f32; 4],
    viewport_time: [f32; 4],
    parameters: [f32; 4],
    kind: u32,
}

struct Vulkan {
    _entry: Entry,
    instance: ash::Instance,
    device: ash::Device,
    physical_device: vk::PhysicalDevice,
    queue: vk::Queue,
    queue_family: u32,
    scanout: Option<u64>,
}

impl Vulkan {
    fn new(drm_device: Option<(i64, i64)>, extent: [u32; 2]) -> Result<Rc<Self>> {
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
        let result = (|| {
            for physical_device in unsafe { instance.enumerate_physical_devices()? } {
                let properties =
                    unsafe { instance.get_physical_device_properties(physical_device) };
                if properties.api_version < vk::API_VERSION_1_3 {
                    continue;
                }
                if extent[0] > properties.limits.max_image_dimension2_d
                    || extent[1] > properties.limits.max_image_dimension2_d
                    || extent[0] > properties.limits.max_viewport_dimensions[0]
                    || extent[1] > properties.limits.max_viewport_dimensions[1]
                    || extent[0] > properties.limits.max_framebuffer_width
                    || extent[1] > properties.limits.max_framebuffer_height
                    || !unsafe {
                        instance.get_physical_device_format_properties(
                            physical_device,
                            vk::Format::B8G8R8A8_UNORM,
                        )
                    }
                    .optimal_tiling_features
                    .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE)
                {
                    continue;
                }
                let extensions =
                    unsafe { instance.enumerate_device_extension_properties(physical_device)? };
                let has_extension = |required: &std::ffi::CStr| {
                    extensions.iter().any(|extension| {
                        extension
                            .extension_name_as_c_str()
                            .is_ok_and(|name| name == required)
                    })
                };
                let scanout = if let Some((major, minor)) = drm_device {
                    if !has_extension(ash::ext::physical_device_drm::NAME)
                        || !has_extension(ash::khr::external_memory_fd::NAME)
                        || !has_extension(ash::ext::external_memory_dma_buf::NAME)
                        || !has_extension(ash::ext::image_drm_format_modifier::NAME)
                        || !has_extension(ash::ext::queue_family_foreign::NAME)
                    {
                        continue;
                    }
                    let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
                    let mut properties =
                        vk::PhysicalDeviceProperties2::default().push_next(&mut drm);
                    unsafe {
                        instance.get_physical_device_properties2(physical_device, &mut properties)
                    };
                    if drm.has_primary == vk::FALSE
                        || drm.primary_major != major
                        || drm.primary_minor != minor
                    {
                        continue;
                    }
                    let Some(modifier) = exportable_modifier(&instance, physical_device, extent)?
                    else {
                        continue;
                    };
                    Some(modifier)
                } else {
                    None
                };
                if scanout.is_none()
                    && !unsafe {
                        instance
                            .get_physical_device_format_properties(physical_device, COLOR_FORMAT)
                    }
                    .optimal_tiling_features
                    .contains(
                        vk::FormatFeatureFlags::COLOR_ATTACHMENT
                            | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND,
                    )
                {
                    continue;
                }
                let mut vulkan13 = vk::PhysicalDeviceVulkan13Features::default();
                let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut vulkan13);
                unsafe { instance.get_physical_device_features2(physical_device, &mut features) };
                if vulkan13.dynamic_rendering == vk::FALSE
                    || vulkan13.synchronization2 == vk::FALSE
                    || properties.limits.max_push_constants_size < size_of::<PushConstants>() as u32
                {
                    continue;
                }
                let queues = unsafe {
                    instance.get_physical_device_queue_family_properties(physical_device)
                };
                let Some(queue_family) = queues
                    .iter()
                    .position(|queue| queue.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                else {
                    continue;
                };
                let priorities = [1.0];
                let queue_info = vk::DeviceQueueCreateInfo::default()
                    .queue_family_index(queue_family as u32)
                    .queue_priorities(&priorities);
                let mut enabled13 = vk::PhysicalDeviceVulkan13Features::default()
                    .dynamic_rendering(true)
                    .synchronization2(true);
                let device_extensions = if scanout.is_some() {
                    vec![
                        ash::ext::physical_device_drm::NAME.as_ptr(),
                        ash::khr::external_memory_fd::NAME.as_ptr(),
                        ash::ext::external_memory_dma_buf::NAME.as_ptr(),
                        ash::ext::image_drm_format_modifier::NAME.as_ptr(),
                        ash::ext::queue_family_foreign::NAME.as_ptr(),
                    ]
                } else {
                    Vec::new()
                };
                let device_info = vk::DeviceCreateInfo::default()
                    .queue_create_infos(std::slice::from_ref(&queue_info))
                    .enabled_extension_names(&device_extensions)
                    .push_next(&mut enabled13);
                let device =
                    unsafe { instance.create_device(physical_device, &device_info, None)? };
                let queue = unsafe { device.get_device_queue(queue_family as u32, 0) };
                return Ok((physical_device, device, queue, queue_family as u32, scanout));
            }
            Err("no Vulkan 1.3 graphics device with Dynamic Rendering and Synchronization2".into())
        })();
        match result {
            Ok((physical_device, device, queue, queue_family, scanout)) => Ok(Rc::new(Self {
                _entry: entry,
                instance,
                device,
                physical_device,
                queue,
                queue_family,
                scanout,
            })),
            Err(error) => {
                unsafe { instance.destroy_instance(None) };
                Err(error)
            }
        }
    }

    fn memory_type(
        &self,
        allowed: u32,
        flags: vk::MemoryPropertyFlags,
    ) -> Result<(u32, vk::MemoryPropertyFlags)> {
        let mut properties = vk::PhysicalDeviceMemoryProperties2::default();
        unsafe {
            self.instance
                .get_physical_device_memory_properties2(self.physical_device, &mut properties)
        };
        (0..properties.memory_properties.memory_type_count)
            .find_map(|index| {
                let properties = properties.memory_properties.memory_types[index as usize];
                (allowed & (1u32 << index) != 0 && properties.property_flags.contains(flags))
                    .then_some((index, properties.property_flags))
            })
            .ok_or_else(|| "no compatible Vulkan memory type".into())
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

struct Staging {
    vulkan: Rc<Vulkan>,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
}

impl Drop for Staging {
    fn drop(&mut self) {
        unsafe {
            if !self.buffer.is_null() {
                self.vulkan.device.destroy_buffer(self.buffer, None);
            }
            if !self.memory.is_null() {
                self.vulkan.device.free_memory(self.memory, None);
            }
        }
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        unsafe {
            if !self.view.is_null() {
                self.vulkan.device.destroy_image_view(self.view, None);
            }
            if !self.image.is_null() {
                self.vulkan.device.destroy_image(self.image, None);
            }
            if !self.memory.is_null() {
                self.vulkan.device.free_memory(self.memory, None);
            }
        }
    }
}

impl Texture {
    fn initialize(&mut self, width: u32, height: u32, pixels: &[u8]) -> Result<()> {
        let device = &self.vulkan.device;
        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::B8G8R8A8_UNORM)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        self.image = unsafe { device.create_image(&image_info, None)? };
        let requirements = unsafe { device.get_image_memory_requirements(self.image) };
        let (memory_type, _) = self.vulkan.memory_type(
            requirements.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        self.memory = unsafe {
            device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )?
        };
        unsafe { device.bind_image_memory(self.image, self.memory, 0)? };
        self.view = unsafe {
            device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(self.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(vk::Format::B8G8R8A8_UNORM)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    }),
                None,
            )?
        };

        let mut staging = Staging {
            vulkan: Rc::clone(&self.vulkan),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
        };
        staging.buffer = unsafe {
            device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(pixels.len() as u64)
                    .usage(vk::BufferUsageFlags::TRANSFER_SRC)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?
        };
        let requirements = unsafe { device.get_buffer_memory_requirements(staging.buffer) };
        let (memory_type, memory_flags) = self.vulkan.memory_type(
            requirements.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE,
        )?;
        staging.memory = unsafe {
            device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )?
        };
        unsafe { device.bind_buffer_memory(staging.buffer, staging.memory, 0)? };
        let mapped = unsafe {
            device.map_memory(
                staging.memory,
                0,
                vk::WHOLE_SIZE,
                vk::MemoryMapFlags::empty(),
            )?
        };
        unsafe {
            mapped
                .cast::<u8>()
                .copy_from_nonoverlapping(pixels.as_ptr(), pixels.len())
        };
        let flush_result = if memory_flags.contains(vk::MemoryPropertyFlags::HOST_COHERENT) {
            Ok(())
        } else {
            unsafe {
                device.flush_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                    .memory(staging.memory)
                    .offset(0)
                    .size(vk::WHOLE_SIZE)])
            }
        };
        unsafe { device.unmap_memory(staging.memory) };
        flush_result?;
        *self.staging.get_mut() = Some(staging);
        Ok(())
    }
}

struct Submission {
    target: RenderTargetId,
    _textures: Vec<TextureRef>,
    uploaded: Vec<TextureRef>,
}

struct RenderTarget {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    initialized: bool,
    scanout: Option<(u64, u32, u32)>,
}

impl Default for RenderTarget {
    fn default() -> Self {
        Self {
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            initialized: false,
            scanout: None,
        }
    }
}

pub struct Renderer {
    vulkan: Rc<Vulkan>,
    extent: vk::Extent2D,
    targets: [RenderTarget; 2],
    pipeline_layout: vk::PipelineLayout,
    pipelines: Vec<vk::Pipeline>,
    descriptor_set_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    sampler: vk::Sampler,
    white_texture: Option<TextureRef>,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    fence: vk::Fence,
    in_flight: Option<Submission>,
}

impl Renderer {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        Self::new_inner(width, height, None)
    }

    pub fn new_for_drm(width: u32, height: u32, drm_major: i64, drm_minor: i64) -> Result<Self> {
        Self::new_inner(width, height, Some((drm_major, drm_minor)))
    }

    fn new_inner(width: u32, height: u32, drm_device: Option<(i64, i64)>) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err("render target extent must be nonzero".into());
        }
        let mut renderer = Self {
            vulkan: Vulkan::new(drm_device, [width, height])?,
            extent: vk::Extent2D { width, height },
            targets: [RenderTarget::default(), RenderTarget::default()],
            pipeline_layout: vk::PipelineLayout::null(),
            pipelines: Vec::new(),
            descriptor_set_layout: vk::DescriptorSetLayout::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            sampler: vk::Sampler::null(),
            white_texture: None,
            command_pool: vk::CommandPool::null(),
            command_buffer: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            in_flight: None,
        };
        renderer.initialize()?;
        Ok(renderer)
    }

    pub fn export_target(&self, id: RenderTargetId) -> Result<RenderTargetInfo> {
        let target = &self.targets[id.index()];
        let Some((modifier, pitch, offset)) = target.scanout else {
            return Err("renderer was not created for DRM scanout".into());
        };
        let fd_info = vk::MemoryGetFdInfoKHR::default()
            .memory(target.memory)
            .handle_type(DMA_BUF);
        let external_fd =
            ash::khr::external_memory_fd::Device::new(&self.vulkan.instance, &self.vulkan.device);
        let raw_fd = unsafe { external_fd.get_memory_fd(&fd_info)? };
        Ok(RenderTargetInfo {
            fd: unsafe { OwnedFd::from_raw_fd(raw_fd) },
            size: [self.extent.width, self.extent.height],
            format: DRM_FORMAT_ARGB8888,
            modifier,
            pitch,
            offset,
        })
    }

    pub fn upload_texture(
        &self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureRef> {
        let byte_len = width
            .checked_mul(height)
            .and_then(|size| size.checked_mul(4))
            .ok_or("texture extent overflows byte size")? as usize;
        if width == 0 || height == 0 || pixels.len() != byte_len {
            return Err("texture pixels must contain exactly width * height * 4 bytes".into());
        }
        let mut texture = Texture {
            vulkan: Rc::clone(&self.vulkan),
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            width,
            height,
            format,
            staging: RefCell::new(None),
        };
        texture.initialize(width, height, pixels)?;
        Ok(Rc::new(texture))
    }

    pub fn register_shader(&mut self, shader: ShaderSource) -> Result<ShaderId> {
        if self.pipelines.len() > MAX_CUSTOM_SHADERS {
            return Err("renderer custom shader limit exceeded".into());
        }
        let id = ShaderId(self.pipelines.len());
        self.create_pipeline(
            shader
                .vertex_spirv
                .unwrap_or(include_bytes!(concat!(env!("OUT_DIR"), "/vertex.spv"))),
            shader.fragment_spirv,
        )?;
        Ok(id)
    }

    fn initialize(&mut self) -> Result<()> {
        let vulkan = Rc::clone(&self.vulkan);
        let device = &vulkan.device;
        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(COLOR_FORMAT)
            .extent(vk::Extent3D {
                width: self.extent.width,
                height: self.extent.height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        for target in &mut self.targets {
            target.image = if let Some(modifier) = vulkan.scanout {
                let modifiers = [modifier];
                let mut modifier_info = vk::ImageDrmFormatModifierListCreateInfoEXT::default()
                    .drm_format_modifiers(&modifiers);
                let mut external_info =
                    vk::ExternalMemoryImageCreateInfo::default().handle_types(DMA_BUF);
                let scanout_info = image_info
                    .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                    .push_next(&mut modifier_info)
                    .push_next(&mut external_info);
                unsafe { device.create_image(&scanout_info, None)? }
            } else {
                unsafe { device.create_image(&image_info, None)? }
            };
            let requirements = unsafe { device.get_image_memory_requirements(target.image) };
            let (memory_type, _) = vulkan.memory_type(
                requirements.memory_type_bits,
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            )?;
            if let Some(modifier) = vulkan.scanout {
                let mut export_info = vk::ExportMemoryAllocateInfo::default().handle_types(DMA_BUF);
                let mut dedicated_info =
                    vk::MemoryDedicatedAllocateInfo::default().image(target.image);
                let allocation = vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type)
                    .push_next(&mut export_info)
                    .push_next(&mut dedicated_info);
                target.memory = unsafe { device.allocate_memory(&allocation, None)? };
                unsafe { device.bind_image_memory(target.image, target.memory, 0)? };
                let layout = unsafe {
                    device.get_image_subresource_layout(
                        target.image,
                        vk::ImageSubresource::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .mip_level(0)
                            .array_layer(0),
                    )
                };
                target.scanout = Some((
                    modifier,
                    layout.row_pitch.try_into()?,
                    layout.offset.try_into()?,
                ));
            } else {
                target.memory = unsafe {
                    device.allocate_memory(
                        &vk::MemoryAllocateInfo::default()
                            .allocation_size(requirements.size)
                            .memory_type_index(memory_type),
                        None,
                    )?
                };
                unsafe { device.bind_image_memory(target.image, target.memory, 0)? };
            }
            target.view = unsafe {
                device.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(target.image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(COLOR_FORMAT)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )?
            };
        }
        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(self.vulkan.queue_family);
        self.command_pool = unsafe { device.create_command_pool(&pool_info, None)? };
        let allocate_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        self.command_buffer = unsafe { device.allocate_command_buffers(&allocate_info)?[0] };
        self.fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None)? };
        let binding = vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT);
        let sampler_binding = vk::DescriptorSetLayoutBinding::default()
            .binding(1)
            .descriptor_type(vk::DescriptorType::SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT);
        self.descriptor_set_layout = unsafe {
            device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&[binding, sampler_binding]),
                None,
            )?
        };
        let pool_sizes = [
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(MAX_DRAW_ITEMS as u32),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLER)
                .descriptor_count(MAX_DRAW_ITEMS as u32),
        ];
        self.descriptor_pool = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(MAX_DRAW_ITEMS as u32)
                    .pool_sizes(&pool_sizes),
                None,
            )?
        };
        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::NEAREST)
            .min_filter(vk::Filter::NEAREST)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .max_lod(0.0);
        self.sampler = unsafe { device.create_sampler(&sampler_info, None)? };
        self.create_pipeline(
            include_bytes!(concat!(env!("OUT_DIR"), "/vertex.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/fragment.spv")),
        )?;
        self.white_texture =
            Some(self.upload_texture(1, 1, TextureFormat::Xrgb8888, &[255, 255, 255, 255])?);
        Ok(())
    }

    fn create_pipeline(&mut self, vertex_bytes: &[u8], fragment_bytes: &[u8]) -> Result<()> {
        let device = &self.vulkan.device;
        let vertex_words = spirv(vertex_bytes)?;
        let fragment_words = spirv(fragment_bytes)?;
        let vertex_info = vk::ShaderModuleCreateInfo::default().code(&vertex_words);
        let vertex = unsafe { device.create_shader_module(&vertex_info, None)? };
        let fragment = match unsafe {
            device.create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&fragment_words),
                None,
            )
        } {
            Ok(module) => module,
            Err(error) => {
                unsafe { device.destroy_shader_module(vertex, None) };
                return Err(error.into());
            }
        };

        let result = self.create_graphics_pipeline(vertex, fragment);
        unsafe {
            self.vulkan.device.destroy_shader_module(vertex, None);
            self.vulkan.device.destroy_shader_module(fragment, None);
        }
        result
    }

    fn create_graphics_pipeline(
        &mut self,
        vertex: vk::ShaderModule,
        fragment: vk::ShaderModule,
    ) -> Result<()> {
        let device = &self.vulkan.device;
        let push_range = vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<PushConstants>() as u32);
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(std::slice::from_ref(&self.descriptor_set_layout))
            .push_constant_ranges(std::slice::from_ref(&push_range));
        if self.pipeline_layout.is_null() {
            self.pipeline_layout = unsafe { device.create_pipeline_layout(&layout_info, None)? };
        }

        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vertex)
                .name(c"vertexMain"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fragment)
                .name(c"fragmentMain"),
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let blend = vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let blend_state = vk::PipelineColorBlendStateCreateInfo::default()
            .attachments(std::slice::from_ref(&blend));
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let formats = [COLOR_FORMAT];
        let mut rendering =
            vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        let pipeline_info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .color_blend_state(&blend_state)
            .dynamic_state(&dynamic)
            .layout(self.pipeline_layout)
            .push_next(&mut rendering);
        let pipeline = match unsafe {
            device.create_graphics_pipelines(vk::PipelineCache::null(), &[pipeline_info], None)
        } {
            Ok(pipelines) => pipelines[0],
            Err((pipelines, error)) => {
                for pipeline in pipelines {
                    unsafe { device.destroy_pipeline(pipeline, None) };
                }
                return Err(error.into());
            }
        };
        self.pipelines.push(pipeline);
        Ok(())
    }

    pub fn render(
        &mut self,
        target_id: RenderTargetId,
        items: &[DrawItem],
        time: f32,
    ) -> Result<()> {
        if self.in_flight.is_some() {
            return Err("renderer has an unfinished submission".into());
        }
        if !time.is_finite()
            || items.iter().any(|item| {
                item.shader.0 >= self.pipelines.len()
                    || item.parameters.iter().any(|value| !value.is_finite())
            })
        {
            return Err("draw items contain an invalid shader or parameter".into());
        }
        if items.len() > MAX_DRAW_ITEMS {
            return Err("draw list exceeds the renderer's finite descriptor limit".into());
        }
        let target = &self.targets[target_id.index()];
        let device = &self.vulkan.device;
        unsafe {
            device.reset_descriptor_pool(
                self.descriptor_pool,
                vk::DescriptorPoolResetFlags::empty(),
            )?;
        }
        let layouts = vec![self.descriptor_set_layout; items.len()];
        let descriptor_sets = if layouts.is_empty() {
            Vec::new()
        } else {
            unsafe {
                device.allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(self.descriptor_pool)
                        .set_layouts(&layouts),
                )?
            }
        };
        let white = self
            .white_texture
            .as_ref()
            .ok_or("renderer white texture is not initialized")?;
        let mut textures = Vec::with_capacity(items.len());
        let mut uploads = Vec::new();
        for (item, set) in items.iter().zip(&descriptor_sets) {
            let texture = match &item.content {
                Content::Solid(_) => Rc::clone(white),
                Content::Texture(texture) => Rc::clone(texture),
            };
            if texture.staging.borrow().is_some()
                && !uploads
                    .iter()
                    .any(|uploaded: &TextureRef| Rc::ptr_eq(uploaded, &texture))
            {
                uploads.push(Rc::clone(&texture));
            }
            textures.push(Rc::clone(&texture));
            let image_info = vk::DescriptorImageInfo::default()
                .image_view(texture.view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            let sampler_info = vk::DescriptorImageInfo::default().sampler(self.sampler);
            let writes = [
                vk::WriteDescriptorSet::default()
                    .dst_set(*set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(std::slice::from_ref(&image_info)),
                vk::WriteDescriptorSet::default()
                    .dst_set(*set)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .image_info(std::slice::from_ref(&sampler_info)),
            ];
            unsafe { device.update_descriptor_sets(&writes, &[]) };
        }

        unsafe {
            device
                .reset_command_buffer(self.command_buffer, vk::CommandBufferResetFlags::empty())?;
            device.reset_fences(&[self.fence])?;
            device.begin_command_buffer(
                self.command_buffer,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            for texture in &uploads {
                self.record_upload(texture);
            }
            let range = vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            };
            let barrier = if target.initialized && self.vulkan.scanout.is_some() {
                vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::NONE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                    .dst_access_mask(
                        vk::AccessFlags2::COLOR_ATTACHMENT_READ
                            | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                    )
                    .old_layout(vk::ImageLayout::GENERAL)
                    .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
                    .dst_queue_family_index(self.vulkan.queue_family)
                    .image(target.image)
                    .subresource_range(range)
            } else {
                vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(if target.initialized {
                        vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT
                    } else {
                        vk::PipelineStageFlags2::NONE
                    })
                    .src_access_mask(if target.initialized {
                        vk::AccessFlags2::COLOR_ATTACHMENT_WRITE
                    } else {
                        vk::AccessFlags2::empty()
                    })
                    .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                    .dst_access_mask(
                        vk::AccessFlags2::COLOR_ATTACHMENT_READ
                            | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                    )
                    .old_layout(if target.initialized {
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
                    } else {
                        vk::ImageLayout::UNDEFINED
                    })
                    .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .image(target.image)
                    .subresource_range(range)
            };
            device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default()
                    .image_memory_barriers(std::slice::from_ref(&barrier)),
            );
            let attachment = vk::RenderingAttachmentInfo::default()
                .image_view(target.view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0.0, 0.0, 0.0, 1.0],
                    },
                });
            let rendering = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: self.extent,
                })
                .layer_count(1)
                .color_attachments(std::slice::from_ref(&attachment));
            device.cmd_begin_rendering(self.command_buffer, &rendering);
            device.cmd_set_viewport(
                self.command_buffer,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: self.extent.width as f32,
                    height: self.extent.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            device.cmd_set_scissor(
                self.command_buffer,
                0,
                &[vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: self.extent,
                }],
            );
            for (item, set) in items.iter().zip(&descriptor_sets) {
                let (kind, color) = match &item.content {
                    Content::Solid(color) => (2, *color),
                    Content::Texture(texture) => (texture.format as u32, [1.0; 4]),
                };
                device.cmd_bind_pipeline(
                    self.command_buffer,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipelines[item.shader.0],
                );
                let push = PushConstants {
                    rect: item.rect,
                    uv01: [item.uv[0][0], item.uv[0][1], item.uv[1][0], item.uv[1][1]],
                    uv23: [item.uv[2][0], item.uv[2][1], item.uv[3][0], item.uv[3][1]],
                    color,
                    viewport_time: [
                        self.extent.width as f32,
                        self.extent.height as f32,
                        time,
                        0.0,
                    ],
                    parameters: item.parameters,
                    kind,
                };
                let bytes = slice::from_raw_parts(
                    (&push as *const PushConstants).cast::<u8>(),
                    size_of::<PushConstants>(),
                );
                device.cmd_push_constants(
                    self.command_buffer,
                    self.pipeline_layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    bytes,
                );
                device.cmd_bind_descriptor_sets(
                    self.command_buffer,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline_layout,
                    0,
                    std::slice::from_ref(set),
                    &[],
                );
                device.cmd_draw(self.command_buffer, 6, 1, 0, 0);
            }
            device.cmd_end_rendering(self.command_buffer);
            if self.vulkan.scanout.is_some() {
                let release = vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                    .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::NONE)
                    .dst_access_mask(vk::AccessFlags2::empty())
                    .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .src_queue_family_index(self.vulkan.queue_family)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
                    .image(target.image)
                    .subresource_range(range);
                device.cmd_pipeline_barrier2(
                    self.command_buffer,
                    &vk::DependencyInfo::default()
                        .image_memory_barriers(std::slice::from_ref(&release)),
                );
            }
            device.end_command_buffer(self.command_buffer)?;
            let command =
                vk::CommandBufferSubmitInfo::default().command_buffer(self.command_buffer);
            let submit =
                vk::SubmitInfo2::default().command_buffer_infos(std::slice::from_ref(&command));
            device.queue_submit2(self.vulkan.queue, &[submit], self.fence)?;
        }
        self.targets[target_id.index()].initialized = true;
        self.in_flight = Some(Submission {
            target: target_id,
            _textures: textures,
            uploaded: uploads,
        });
        Ok(())
    }

    fn record_upload(&self, texture: &Texture) {
        let staging = texture.staging.borrow();
        let Some(staging) = staging.as_ref() else {
            return;
        };
        let range = vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        };
        let image_to_transfer = vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::NONE)
            .dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .image(texture.image)
            .subresource_range(range);
        let buffer_to_transfer = vk::BufferMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::HOST)
            .src_access_mask(vk::AccessFlags2::HOST_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(staging.buffer)
            .offset(0)
            .size(vk::WHOLE_SIZE);
        unsafe {
            self.vulkan.device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default()
                    .image_memory_barriers(std::slice::from_ref(&image_to_transfer))
                    .buffer_memory_barriers(std::slice::from_ref(&buffer_to_transfer)),
            );
            self.vulkan.device.cmd_copy_buffer_to_image(
                self.command_buffer,
                staging.buffer,
                texture.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .image_extent(vk::Extent3D {
                        width: texture.width,
                        height: texture.height,
                        depth: 1,
                    })],
            );
            let to_sample = vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .image(texture.image)
                .subresource_range(range);
            self.vulkan.device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default()
                    .image_memory_barriers(std::slice::from_ref(&to_sample)),
            );
        }
    }

    pub fn poll_completion(&mut self) -> Result<Option<RenderTargetId>> {
        if self.in_flight.is_none() {
            return Ok(None);
        }
        match unsafe { self.vulkan.device.get_fence_status(self.fence) } {
            Ok(true) => {
                let submission = self.in_flight.take().unwrap();
                for texture in &submission.uploaded {
                    texture.staging.borrow_mut().take();
                }
                Ok(Some(submission.target))
            }
            Ok(false) | Err(vk::Result::NOT_READY) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let idle = unsafe { self.vulkan.device.device_wait_idle() }.is_ok();
        if let Some(submission) = self.in_flight.take() {
            if idle {
                for texture in &submission.uploaded {
                    texture.staging.borrow_mut().take();
                }
            }
        }
        unsafe {
            if !self.descriptor_pool.is_null() {
                self.vulkan
                    .device
                    .destroy_descriptor_pool(self.descriptor_pool, None);
            }
            self.white_texture.take();
            if !self.sampler.is_null() {
                self.vulkan.device.destroy_sampler(self.sampler, None);
            }
            if !self.fence.is_null() {
                self.vulkan.device.destroy_fence(self.fence, None);
            }
            if !self.command_pool.is_null() {
                self.vulkan
                    .device
                    .destroy_command_pool(self.command_pool, None);
            }
            for pipeline in self.pipelines.drain(..) {
                self.vulkan.device.destroy_pipeline(pipeline, None);
            }
            if !self.pipeline_layout.is_null() {
                self.vulkan
                    .device
                    .destroy_pipeline_layout(self.pipeline_layout, None);
            }
            if !self.descriptor_set_layout.is_null() {
                self.vulkan
                    .device
                    .destroy_descriptor_set_layout(self.descriptor_set_layout, None);
            }
            for target in &self.targets {
                if !target.view.is_null() {
                    self.vulkan.device.destroy_image_view(target.view, None);
                }
                if !target.image.is_null() {
                    self.vulkan.device.destroy_image(target.image, None);
                }
                if !target.memory.is_null() {
                    self.vulkan.device.free_memory(target.memory, None);
                }
            }
        }
    }
}

fn spirv(bytes: &[u8]) -> Result<Vec<u32>> {
    if bytes.len() % size_of::<u32>() != 0 {
        return Err("shader has an invalid SPIR-V byte length".into());
    }
    let words: Vec<_> = bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
        .collect();
    if words.first() != Some(&0x0723_0203) {
        return Err("shader does not contain valid SPIR-V".into());
    }
    Ok(words)
}

fn exportable_modifier(
    instance: &ash::Instance,
    device: vk::PhysicalDevice,
    extent: [u32; 2],
) -> Result<Option<u64>> {
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
    let mut format_properties = vk::FormatProperties2::default().push_next(&mut list);
    unsafe {
        instance.get_physical_device_format_properties2(
            device,
            COLOR_FORMAT,
            &mut format_properties,
        )
    };
    let mut modifiers = vec![
        vk::DrmFormatModifierPropertiesEXT::default();
        list.drm_format_modifier_count as usize
    ];
    list = list.drm_format_modifier_properties(&mut modifiers);
    let mut format_properties = vk::FormatProperties2::default().push_next(&mut list);
    unsafe {
        instance.get_physical_device_format_properties2(
            device,
            COLOR_FORMAT,
            &mut format_properties,
        )
    };

    for modifier in modifiers {
        if modifier.drm_format_modifier_plane_count != 1
            || !modifier.drm_format_modifier_tiling_features.contains(
                vk::FormatFeatureFlags::COLOR_ATTACHMENT
                    | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND,
            )
        {
            continue;
        }
        let mut external_info =
            vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(DMA_BUF);
        let mut modifier_info = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
            .drm_format_modifier(modifier.drm_format_modifier)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let format_info = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(COLOR_FORMAT)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .push_next(&mut external_info)
            .push_next(&mut modifier_info);
        let mut external_properties = vk::ExternalImageFormatProperties::default();
        let mut image_properties =
            vk::ImageFormatProperties2::default().push_next(&mut external_properties);
        match unsafe {
            instance.get_physical_device_image_format_properties2(
                device,
                &format_info,
                &mut image_properties,
            )
        } {
            Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => continue,
            Err(error) => return Err(error.into()),
            Ok(()) => {}
        }
        let max_extent = image_properties.image_format_properties.max_extent;
        if max_extent.width < extent[0] || max_extent.height < extent[1] {
            continue;
        }
        let memory = external_properties.external_memory_properties;
        if memory
            .external_memory_features
            .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
            && memory.compatible_handle_types.contains(DMA_BUF)
        {
            return Ok(Some(modifier.drm_format_modifier));
        }
    }
    Ok(None)
}
