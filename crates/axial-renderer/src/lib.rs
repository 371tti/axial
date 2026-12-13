mod commands;
mod device;
mod resource;
mod shader;

use ash::vk;
use device::{DrmDevice, Vulkan};
use resource::{Buffer, Image};
use std::{cell::RefCell, error::Error, mem::MaybeUninit, os::fd::OwnedFd, rc::Rc};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const COLOR_FORMAT: vk::Format = vk::Format::B8G8R8A8_SRGB;
const MAX_DRAW_ITEMS: usize = 4096;
const MAX_CUSTOM_SHADERS: usize = 64;
const DMA_BUF: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;
const TEXTURE_FORMAT: vk::Format = vk::Format::B8G8R8A8_UNORM;

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum TextureFormat {
    Argb8888Premultiplied = 0,
    Xrgb8888 = 1,
}

pub struct Texture {
    image: Image,
    format: TextureFormat,
    staging: RefCell<Option<Buffer>>,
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

/// Trusted Slang stages compiled to SPIR-V. Vertex stages must respect the interpolated rect.
/// The fragment returns linear-premultiplied RGBA; `viewportTime.z` and `parameters` are WM values.
#[derive(Clone, Copy)]
pub struct ShaderSource {
    pub vertex_spirv: Option<&'static [u8]>,
    pub fragment_spirv: &'static [u8],
}

pub const FADE_SHADER: ShaderSource = ShaderSource {
    vertex_spirv: None,
    fragment_spirv: include_bytes!(concat!(env!("OUT_DIR"), "/fade.spv")),
};

pub const GRID_SHADER: ShaderSource = ShaderSource {
    vertex_spirv: None,
    fragment_spirv: include_bytes!(concat!(env!("OUT_DIR"), "/grid.spv")),
};

#[derive(Clone, Copy, Debug)]
pub struct BezierSample {
    /// Parameter solving x(t) = elapsed / duration, shared by every vertex.
    pub t: f32,
    pub y: [f32; 2],
}

impl BezierSample {
    pub fn is_valid(self) -> bool {
        (0.0..=1.0).contains(&self.t) && self.y.into_iter().all(f32::is_finite)
    }

    /// Same polynomial as the shader, for input, culling and interrupted gestures.
    pub fn value(self) -> f32 {
        let t = self.t;
        let s = 1. - t;
        3. * s * t * (s * self.y[0] + t * self.y[1]) + t * t * t
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Transition {
    pub from: [f32; 4],
    pub easing: BezierSample,
}

pub struct DrawItem {
    pub rect: [f32; 4],
    pub transition: Option<Transition>,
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
    from_rect: [f32; 4],
    easing_y: [f32; 2],
    kind: u32,
}

struct Submission {
    target: RenderTargetId,
    // Keep even the target alive if a stuck submission has to be abandoned at shutdown.
    _image: Rc<Image>,
    textures: Vec<TextureRef>,
    readback: Option<Buffer>,
}

struct RenderTarget {
    image: Rc<Image>,
    layout: vk::ImageLayout,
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
    white_texture: TextureRef,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    fence: vk::Fence,
    in_flight: Option<Submission>,
}

pub fn is_device_lost(error: &(dyn Error + 'static)) -> bool {
    error.downcast_ref::<vk::Result>() == Some(&vk::Result::ERROR_DEVICE_LOST)
}

fn byte_len(width: u32, height: u32) -> Result<usize> {
    let bytes = u64::from(width) * u64::from(height);
    if bytes == 0 || bytes > isize::MAX as u64 / 4 {
        return Err("invalid BGRA8 image extent".into());
    }
    Ok(bytes as usize * 4)
}

impl Texture {
    fn new(
        vulkan: &Rc<Vulkan>,
        width: u32,
        height: u32,
        format: TextureFormat,
        fill: impl FnOnce(&mut [MaybeUninit<u8>]) -> Result<&mut [u8]>,
    ) -> Result<TextureRef> {
        let len = byte_len(width, height)?;
        if width.max(height) > vulkan.limits.max_image_dimension2_d {
            return Err("texture exceeds Vulkan image dimension limit".into());
        }
        let image = Image::texture(vulkan, vk::Extent2D { width, height })?;
        let mut staging = Buffer::new(vulkan, len, vk::BufferUsageFlags::TRANSFER_SRC)?;
        staging.fill(fill)?;
        Ok(Rc::new(Self {
            image,
            format,
            staging: RefCell::new(Some(staging)),
        }))
    }
}

/// The Vulkan device must be selected before the display allocator chooses a layout.
pub struct DrmRenderer {
    vulkan: Rc<Vulkan>,
    extent: vk::Extent2D,
}

impl DrmRenderer {
    pub fn new(
        width: u32,
        height: u32,
        drm_major: i64,
        drm_minor: i64,
        format: u32,
        modifiers: &[u64],
    ) -> Result<Self> {
        if !matches!(&format.to_le_bytes(), b"AR24" | b"XR24") || modifiers.is_empty() {
            return Err("KMS must supply AR24 or XR24 and explicit DRM modifiers".into());
        }
        byte_len(width, height)?;
        let extent = vk::Extent2D { width, height };
        let vulkan = Vulkan::new(
            Some(DrmDevice {
                major: drm_major,
                minor: drm_minor,
                format,
                modifiers,
            }),
            extent,
        )?;
        Ok(Self { vulkan, extent })
    }

    pub fn modifiers(&self) -> &[u64] {
        &self.vulkan.scanout.as_ref().unwrap().modifiers
    }

    pub fn bind(self, [first, second]: [RenderTargetInfo; 2]) -> Result<Renderer> {
        if first.modifier != second.modifier {
            return Err("scanout buffers must have a common modifier".into());
        }
        Renderer::new_inner(self.vulkan, self.extent, [Some(first), Some(second)])
    }
}

impl Renderer {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        byte_len(width, height)?;
        let extent = vk::Extent2D { width, height };
        Self::new_inner(Vulkan::new(None, extent)?, extent, [None, None])
    }

    fn new_inner(
        vulkan: Rc<Vulkan>,
        extent: vk::Extent2D,
        buffers: [Option<RenderTargetInfo>; 2],
    ) -> Result<Self> {
        let [first, second] = buffers.map(|buffer| -> Result<RenderTarget> {
            Ok(RenderTarget {
                image: Rc::new(Image::target(&vulkan, extent, buffer)?),
                layout: vk::ImageLayout::UNDEFINED,
            })
        });
        let mut renderer = Self {
            extent,
            targets: [first?, second?],
            pipeline_layout: vk::PipelineLayout::null(),
            pipelines: Vec::new(),
            descriptor_set_layout: vk::DescriptorSetLayout::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            sampler: vk::Sampler::null(),
            white_texture: Texture::new(&vulkan, 1, 1, TextureFormat::Xrgb8888, |dest| {
                Ok(dest.write_copy_of_slice(&[255; 4]))
            })?,
            command_pool: vk::CommandPool::null(),
            command_buffer: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            in_flight: None,
            vulkan,
        };
        renderer.initialize()?;
        Ok(renderer)
    }

    /// Fill the mapped staging allocation and return its fully initialized slice.
    /// An error drops both allocations without scheduling an upload.
    pub fn upload_shm(
        &self,
        width: u32,
        height: u32,
        format: TextureFormat,
        fill: impl FnOnce(&mut [MaybeUninit<u8>]) -> Result<&mut [u8]>,
    ) -> Result<TextureRef> {
        Texture::new(&self.vulkan, width, height, format, fill)
    }

    pub fn upload_texture(
        &self,
        width: u32,
        height: u32,
        format: TextureFormat,
        pixels: &[u8],
    ) -> Result<TextureRef> {
        if pixels.len() != byte_len(width, height)? {
            return Err("texture pixels must contain exactly width * height * 4 bytes".into());
        }
        self.upload_shm(width, height, format, |dest| {
            Ok(dest.write_copy_of_slice(pixels))
        })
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
        let device = &self.vulkan.device;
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
        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::NEAREST)
            .min_filter(vk::Filter::NEAREST)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .max_lod(0.0);
        self.sampler = unsafe { device.create_sampler(&sampler_info, None)? };
        let binding = vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT);
        let samplers = [self.sampler];
        let sampler_binding = vk::DescriptorSetLayoutBinding::default()
            .binding(1)
            .descriptor_type(vk::DescriptorType::SAMPLER)
            .immutable_samplers(&samplers)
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
        self.create_pipeline(
            include_bytes!(concat!(env!("OUT_DIR"), "/vertex.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/fragment.spv")),
        )
    }

    pub fn render(&mut self, id: RenderTargetId, items: &[DrawItem], time: f32) -> Result<()> {
        self.submit(id, items, time, None)
    }

    /// Synchronous offscreen verification. Pixels are tightly packed sRGB BGRA8.
    /// The display path never requests a copy or waits for this fence.
    pub fn render_offscreen(
        &mut self,
        id: RenderTargetId,
        items: &[DrawItem],
        time: f32,
    ) -> Result<Vec<u8>> {
        if self.vulkan.scanout.is_some() {
            return Err("cannot read back externally owned scanout images".into());
        }
        let len = byte_len(self.extent.width, self.extent.height)?;
        let buffer = Buffer::new(&self.vulkan, len, vk::BufferUsageFlags::TRANSFER_DST)?;
        self.submit(id, items, time, Some(buffer))?;
        self.wait_for_submission()?;
        self.complete().readback.unwrap().read()
    }

    pub fn in_flight(&self) -> Option<RenderTargetId> {
        self.in_flight.as_ref().map(|s| s.target)
    }

    pub fn poll_completion(&mut self) -> Result<Option<RenderTargetId>> {
        if self.in_flight.is_some() && unsafe { self.vulkan.device.get_fence_status(self.fence)? } {
            Ok(Some(self.complete().target))
        } else {
            Ok(None)
        }
    }

    fn complete(&mut self) -> Submission {
        let submission = self.in_flight.take().unwrap();
        for texture in &submission.textures {
            texture.staging.take();
        }
        submission
    }

    fn wait_for_submission(&self) -> std::result::Result<(), vk::Result> {
        unsafe {
            self.vulkan
                .device
                .wait_for_fences(&[self.fence], true, 2_000_000_000)
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if self.in_flight.is_some()
            && let Err(error) = self.wait_for_submission()
        {
            // A lost device permits destruction, never presentation. A timeout provides
            // no such guarantee. Leave the pending command's resources to process exit.
            if error != vk::Result::ERROR_DEVICE_LOST {
                eprintln!("GPU shutdown failed ({error:?}), retaining pending resources");
                std::mem::forget(self.in_flight.take());
                return;
            }
        }
        let device = &self.vulkan.device;
        unsafe {
            device.destroy_command_pool(self.command_pool, None);
            device.destroy_fence(self.fence, None);
            device.destroy_descriptor_pool(self.descriptor_pool, None);
            for pipeline in self.pipelines.drain(..) {
                device.destroy_pipeline(pipeline, None);
            }
            device.destroy_pipeline_layout(self.pipeline_layout, None);
            device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
            device.destroy_sampler(self.sampler, None);
        }
    }
}
