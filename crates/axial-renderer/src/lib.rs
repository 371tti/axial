mod commands;
mod completion;
mod device;
mod frame;
mod resource;
mod shader;

pub use axial_core::{
    BezierSample, Decoration, FULL_UV, RoundedClip, ShaderId, Transition,
    damage::{self, Composition, Revision},
};
pub use frame::{DrawMode, Frame};

use ash::vk;
use damage::Region;
use device::Vulkan;
pub use device::{Gpu, ScanoutUsage, drm_sysfs};
use resource::{Buffer, Image, Upload};
use smallvec::SmallVec;
use std::{
    borrow::Cow,
    cell::{Cell, Ref, RefCell},
    collections::HashMap,
    error::Error,
    mem::MaybeUninit,
    os::fd::{AsFd, OwnedFd},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const COLOR_FORMAT: vk::Format = vk::Format::B8G8R8A8_SRGB;
const MAX_DRAW_ITEMS: usize = 4096;
const MAX_CUSTOM_SHADERS: usize = 64;
const DMA_BUF: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;
const TEXTURE_FORMAT: vk::Format = vk::Format::B8G8R8A8_UNORM;
pub const DRM_FORMAT_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");
pub const DRM_FORMAT_XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

#[repr(u32)]
#[derive(Clone, Copy, PartialEq)]
pub enum TextureFormat {
    Argb8888Premultiplied = 0,
    Xrgb8888 = 1,
}

pub struct Texture {
    image: Rc<Image>,
    format: TextureFormat,
    history: damage::History,
    source: TextureSource,
}

enum TextureSource {
    Shm(RefCell<Option<Upload>>),
    // Each attach holds its own lease even when the underlying image is shared.
    Dmabuf {
        lease: Arc<dyn AsFd>,
        explicit_sync: bool,
    },
}

pub struct ImportedTexture {
    image: Rc<Image>,
    format: TextureFormat,
}

impl ImportedTexture {
    pub fn attach(
        &self,
        lease: Arc<dyn AsFd>,
        explicit_sync: bool,
        previous: Option<(&mut TextureRef, &[[u32; 4]])>,
    ) -> TextureRef {
        Rc::new(Texture {
            image: self.image.clone(),
            format: self.format,
            history: previous
                .filter(|(old, _)| {
                    old.image.extent == self.image.extent && old.format == self.format
                })
                .map(|(old, rects)| old.history.next(damage::Region::new(rects)))
                .unwrap_or_default(),
            source: TextureSource::Dmabuf {
                lease,
                explicit_sync,
            },
        })
    }
}

pub type TextureRef = Rc<Texture>;

pub type DrawItem = axial_core::DrawItem<TextureRef>;
pub type Content = axial_core::Content<TextureRef>;

impl axial_core::Image for Texture {
    fn size(&self) -> [u32; 2] {
        self.size()
    }
    fn is_opaque(&self) -> bool {
        self.is_opaque()
    }
    fn history(&self) -> &damage::History {
        &self.history
    }
}

/// Trusted Slang stages compiled to SPIR-V. Vertex stages must respect the interpolated rect.
/// The fragment returns linear-premultiplied RGBA; `viewportTime.z` and `parameters` are WM values.
#[derive(PartialEq, Eq)]
pub struct ShaderSource {
    pub vertex_spirv: Option<&'static [u8]>,
    pub fragment_spirv: Cow<'static, [u8]>,
    pub uses_time: bool,
}

struct Pipeline {
    handle: vk::Pipeline,
    bounded: bool,
    uses_time: bool,
}

pub const FADE_SHADER: ShaderSource = ShaderSource {
    vertex_spirv: None,
    fragment_spirv: Cow::Borrowed(include_bytes!(concat!(env!("OUT_DIR"), "/fade.spv"))),
    uses_time: false,
};

pub const GRID_SHADER: ShaderSource = ShaderSource {
    vertex_spirv: None,
    fragment_spirv: Cow::Borrowed(include_bytes!(concat!(env!("OUT_DIR"), "/grid.spv"))),
    uses_time: false,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RenderTargetId {
    Output(u64),
    Offscreen(u64),
}

impl RenderTargetId {
    pub const FIRST: Self = Self::Output(0);
    pub const SECOND: Self = Self::Output(1);

    pub fn is_offscreen(self) -> bool {
        matches!(self, Self::Offscreen(_))
    }
}

pub struct DmabufInfo {
    pub fd: OwnedFd,
    pub size: [u32; 2],
    pub format: u32,
    pub modifier: u64,
    pub pitch: u32,
    pub offset: u32,
}

#[repr(C)]
#[derive(Default)]
struct PushConstants {
    rect: [f32; 4],
    uv01: [f32; 4],
    uv23: [f32; 4],
    color: [f32; 4],
    viewport_time: [f32; 4],
    parameters: [f32; 4],
    from_rect: [f32; 4],
    easing_y: [f32; 2],
    radii: u32,
    flags: u32,
}

enum CopyTo {
    Host(Readback),
    Dmabuf(TextureRef, Region),
}

// A diagnostic overlay belongs to the same image and revision as the scene below it.
struct TargetContent {
    revision: Revision,
    marks: Vec<DrawItem>,
}

#[derive(Default)]
struct Samples {
    textures: Vec<TextureRef>,
    slots: HashMap<vk::ImageView, usize>,
    aliases: Vec<TextureRef>,
}

struct Submission {
    submitted_at: std::time::Instant,
    content: Option<TargetContent>,
    target: RenderTargetId,
    // Keep even the target alive if a stuck submission has to be abandoned at shutdown.
    _image: Rc<Image>,
    _scanout_copy: Option<Rc<Image>>,
    samples: Samples,
    copy: Option<CopyTo>,
    _sync: commands::SubmissionSync,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    Normal,
    Clockwise,
    Half,
    Counterclockwise,
}

impl Rotation {
    fn upright(self, width: usize, pixels: &[u8]) -> std::borrow::Cow<'_, [u8]> {
        if self == Self::Normal {
            return pixels.into();
        }
        let height = pixels.len() / 4 / width;
        let mut result = vec![0; pixels.len()];
        for (y, row) in result.chunks_exact_mut(width * 4).enumerate() {
            for (x, dst) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let i = match self {
                    Self::Clockwise => x * height + (height - 1 - y),
                    Self::Half => pixels.len() / 4 - 1 - (y * width + x),
                    Self::Counterclockwise => (width - 1 - x) * height + y,
                    Self::Normal => unreachable!(
                        "unrotated readback returns the original pixels before the rotation loop"
                    ),
                };
                dst.copy_from_slice(&pixels[i * 4..][..4]);
            }
        }
        result.into()
    }
}

impl RenderTarget {
    fn new(
        gpu: &Rc<Vulkan>,
        extent: vk::Extent2D,
        buffer: Option<(&device::Scanout, DmabufInfo)>,
    ) -> Result<Self> {
        let readable = buffer
            .as_ref()
            .is_none_or(|(s, _)| s.usage != ScanoutUsage::Direct);
        let (image, scanout_copy) = Image::target(gpu, extent, buffer)?;
        Ok(Self {
            image: Rc::new(image),
            scanout_copy: scanout_copy.map(Rc::new),
            transparent: false,
            readable,
            rotation: Rotation::Normal,
            content: None,
            layout: vk::ImageLayout::UNDEFINED,
        })
    }

    fn revision(&self) -> Option<Revision> {
        self.content.as_ref().map(|c| c.revision)
    }

    fn marks(&self) -> &[DrawItem] {
        self.content.as_ref().map_or(&[], |c| &c.marks)
    }

    fn logical_extent(&self) -> [u32; 2] {
        let vk::Extent3D { width, height, .. } = self.image.extent;
        match self.rotation {
            Rotation::Clockwise | Rotation::Counterclockwise => [height, width],
            _ => [width, height],
        }
    }
}

struct RenderTarget {
    transparent: bool,
    content: Option<TargetContent>,
    rotation: Rotation,
    image: Rc<Image>,
    // This display buffer always has the same revision as its private attachment.
    scanout_copy: Option<Rc<Image>>,
    readable: bool,
    layout: vk::ImageLayout,
}

/// Holds unsubmitted pipelines until every part of a settings update is ready.
pub struct PendingShaders<'a> {
    renderer: &'a mut Renderer,
    custom: Vec<Pipeline>,
}

impl PendingShaders<'_> {
    pub fn install(mut self) {
        let renderer = &mut self.renderer;
        let old = renderer.pipelines.split_off(1);
        renderer.pipelines.append(&mut self.custom);
        self.custom = old;
        // A shader index can now refer to different SPIR-V.
        renderer.shader_epoch += 1;
    }
}

impl Drop for PendingShaders<'_> {
    fn drop(&mut self) {
        for pipeline in self.custom.drain(..) {
            unsafe {
                self.renderer
                    .vulkan
                    .device
                    .destroy_pipeline(pipeline.handle, None);
            }
        }
    }
}

pub struct Renderer {
    vulkan: Rc<Vulkan>,
    targets: HashMap<RenderTargetId, RenderTarget>,
    shader_epoch: u64,
    next_target: u64,
    pipeline_layout: vk::PipelineLayout,
    pipelines: Vec<Pipeline>,
    blur_pipeline: vk::Pipeline,
    descriptor_set_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    sampler: vk::Sampler,
    white_texture: TextureRef,
    backdrop: Vec<Image>,
    command_pool: vk::CommandPool,
    commands: commands::replay::Recordings,
    fence: vk::Fence,
    waiter: Option<completion::Waiter>,
    in_flight: Option<Submission>,
    next_frame_id: u64,
    timestamps: Option<vk::QueryPool>,
    timing: Option<SubmissionTime>,
    // A pending upload moves this buffer into its Texture until GPU completion.
    spare_staging: Cell<Option<Buffer>>,
    readback_buffers: HashMap<usize, Buffer>,
}

#[derive(Default, Clone, Copy)]
pub struct SubmissionTime {
    pub frame_id: u64,
    pub recording: Duration,
    /// Host elapsed time inside vkQueueSubmit2, separate from command recording.
    pub submit: Duration,
    /// Pending damage on this target before expanding blur inputs or debug marks.
    pub missing_pixels: Option<u64>,
    pub redraw_pixels: u64,
    pub damage_rects: usize,
    pub redraw_rects: usize,
    pub draw_calls: usize,
    /// Submitted existing commands with the current frame’s input fences.
    pub replayed: bool,
    pub full_redraw: Option<&'static str>,
    pub upload_bytes: u64,
    pub copy_bytes: u64,
    pub scanout_copy_bytes: u64,
    pub submitted: Duration,
}

/// A failed host copy does not invalidate a completed presentation target.
pub struct CompletedFrame {
    pub submitted_at: std::time::Instant,
    pub gpu_time: Option<Duration>,
    pub target: RenderTargetId,
    pub readback: Option<Readback>,
}

/// Completed GPU buffer. Keep it separate from the next submission until consumed.
pub struct Readback {
    transparent: bool,
    rotation: Rotation,
    regions: Region,
    frame_id: u64,
    buffer: Buffer,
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
    fn upload(&self) -> Option<Ref<'_, Upload>> {
        let TextureSource::Shm(staging) = &self.source else {
            return None;
        };
        Ref::filter_map(staging.borrow(), Option::as_ref).ok()
    }

    fn implicit_read(&self) -> Option<&dyn AsFd> {
        match &self.source {
            TextureSource::Dmabuf {
                lease,
                explicit_sync: false,
            } => Some(lease.as_ref()),
            _ => None,
        }
    }

    pub fn upload_pending(&self) -> bool {
        self.upload().is_some()
    }

    /// Bytes read from the client on the last commit, not the accumulated GPU transfer.
    pub fn copied_bytes(&self) -> u64 {
        self.upload().map_or(0, |u| u.written as u64)
    }

    fn staged_bytes(&self) -> u64 {
        self.upload().map_or(0, |u| u.buffer.len as u64)
    }

    pub fn size(&self) -> [u32; 2] {
        [self.image.extent.width, self.image.extent.height]
    }

    pub fn is_opaque(&self) -> bool {
        matches!(self.format, TextureFormat::Xrgb8888)
    }

    fn new(
        vulkan: &Rc<Vulkan>,
        spare: Option<Buffer>,
        extent: vk::Extent2D,
        format: TextureFormat,
        history: damage::History,
        fill: impl for<'a> FnOnce(&[[u32; 4]], &'a mut [MaybeUninit<u8>]) -> Result<&'a mut [u8]>,
    ) -> Result<TextureRef> {
        byte_len(extent.width, extent.height)?;
        if extent.width.max(extent.height) > vulkan.limits.max_image_dimension2_d {
            return Err("texture exceeds Vulkan image dimension limit".into());
        }
        let image = Image::texture(vulkan, extent)?;
        let upload = Upload::stage(
            vulkan,
            spare,
            Region::full([extent.width, extent.height]),
            fill,
        )?;
        Ok(Rc::new(Self {
            image: Rc::new(image),
            format,
            history,
            source: TextureSource::Shm(RefCell::new(Some(upload))),
        }))
    }
}

/// Only publish the imported pair after KMS has tested both framebuffers.
pub struct ScanoutPair([RenderTarget; 2]);

impl Renderer {
    pub fn new(width: u32, height: u32, node: Option<&std::path::Path>) -> Result<Self> {
        byte_len(width, height)?;
        let extent = vk::Extent2D { width, height };
        let mut renderer = Self::new_inner(Gpu::offscreen(node, extent)?)?;
        for id in [RenderTargetId::FIRST, RenderTargetId::SECOND] {
            renderer
                .targets
                .insert(id, RenderTarget::new(&renderer.vulkan, extent, None)?);
        }
        renderer.next_target = 2;
        Ok(renderer)
    }

    pub fn for_display(gpu: &Gpu) -> Result<Self> {
        Self::new_inner(gpu.open(true)?)
    }

    fn new_inner(vulkan: Rc<Vulkan>) -> Result<Self> {
        let mut renderer = Self {
            shader_epoch: 0,
            targets: HashMap::new(),
            next_target: 0,
            pipeline_layout: vk::PipelineLayout::null(),
            pipelines: Vec::new(),
            blur_pipeline: vk::Pipeline::null(),
            descriptor_set_layout: vk::DescriptorSetLayout::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            sampler: vk::Sampler::null(),
            backdrop: Vec::new(),
            white_texture: Texture::new(
                &vulkan,
                None,
                vk::Extent2D {
                    width: 1,
                    height: 1,
                },
                TextureFormat::Xrgb8888,
                Default::default(),
                |_, dest| Ok(dest.write_copy_of_slice(&[255; 4])),
            )?,
            command_pool: vk::CommandPool::null(),
            commands: Default::default(),
            fence: vk::Fence::null(),
            waiter: None,
            in_flight: None,
            next_frame_id: 0,
            timestamps: None,
            timing: None,
            spare_staging: Cell::default(),
            readback_buffers: Default::default(),
            vulkan,
        };
        renderer.initialize()?;
        Ok(renderer)
    }

    /// Reuse an image only when no other consumer (including an in-flight
    /// draw or closing animation) holds it.
    pub fn upload_shm(
        &self,
        width: u32,
        height: u32,
        format: TextureFormat,
        previous: Option<(&mut TextureRef, &[[u32; 4]])>,
        fill: impl for<'a> FnOnce(&[[u32; 4]], &'a mut [MaybeUninit<u8>]) -> Result<&'a mut [u8]>,
    ) -> Result<TextureRef> {
        let extent = vk::Extent2D { width, height };
        let history = if let Some((old, rects)) = previous.filter(|(t, _)| {
            t.size() == [width, height] && t.format == format && t.image.belongs_to(&self.vulkan)
        }) {
            let damage = Region::checked(rects, [width, height])?;
            if let Some(texture) = Rc::get_mut(old)
                && let TextureSource::Shm(staging) = &mut texture.source
            {
                self.stage_damage(staging.get_mut(), &damage, fill)?;
                texture.history.advance(damage);
                return Ok(old.clone());
            }
            // The replacement needs every pixel, but the scene only changed here.
            old.history.next(damage)
        } else {
            Default::default()
        };
        Texture::new(
            &self.vulkan,
            self.spare_staging.take(),
            extent,
            format,
            history,
            fill,
        )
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
        self.upload_shm(width, height, format, None, |_, dest| {
            Ok(dest.write_copy_of_slice(pixels))
        })
    }

    /// Formats and modifiers that this Vulkan device can import for sampled textures.
    pub fn dmabuf_formats(&self) -> &[(u32, u64)] {
        &self.vulkan.import_formats
    }

    pub fn capture_modifiers(&self) -> &[u64] {
        &self.vulkan.capture_modifiers
    }

    pub fn dmabuf_device(&self) -> Option<(u32, u32)> {
        self.vulkan.render_device
    }

    pub fn display_gpu(&self) -> &Gpu {
        self.vulkan
            .display
            .as_ref()
            .expect("KMS scanout requires a renderer initialized with a display GPU")
    }

    pub fn supports_backdrop(&self) -> bool {
        self.targets.values().all(|target| target.readable)
    }

    /// Negotiate the actual plane's extent, format and usage on the shared GPU.
    pub fn prepare_scanout<T>(
        &self,
        [width, height]: [u32; 2],
        format: u32,
        modifiers: &[u64],
        usage: ScanoutUsage,
        allocate: impl FnOnce(&[u64]) -> Result<(T, [DmabufInfo; 2])>,
    ) -> Result<(T, ScanoutPair)> {
        if !matches!(format, DRM_FORMAT_ARGB8888 | DRM_FORMAT_XRGB8888) || modifiers.is_empty() {
            return Err("KMS must supply AR24 or XR24 and explicit DRM modifiers".into());
        }
        byte_len(width, height)?;
        let extent = vk::Extent2D { width, height };
        let scanout = self
            .display_gpu()
            .scanout(extent, format, modifiers, usage)?;
        let (owner, buffers) = allocate(&scanout.modifiers)?;
        if buffers[0].modifier != buffers[1].modifier {
            return Err("scanout buffers must have a common modifier".into());
        }
        let [a, b] =
            buffers.map(|buffer| RenderTarget::new(&self.vulkan, extent, Some((&scanout, buffer))));
        Ok((owner, ScanoutPair([a?, b?])))
    }

    pub fn add_scanout(&mut self, pair: ScanoutPair) -> [RenderTargetId; 2] {
        let ids = [self.next_target, self.next_target + 1].map(RenderTargetId::Output);
        self.targets.extend(ids.into_iter().zip(pair.0));
        self.next_target += 2;
        ids
    }

    /// Import the allocation once. Each attach carries its own release lifetime.
    pub fn import_dmabuf(&self, buffer: DmabufInfo) -> Result<ImportedTexture> {
        if !self
            .vulkan
            .import_formats
            .contains(&(buffer.format, buffer.modifier))
        {
            return Err("unsupported DMA-BUF format or modifier".into());
        }
        let format = match buffer.format {
            DRM_FORMAT_ARGB8888 => TextureFormat::Argb8888Premultiplied,
            DRM_FORMAT_XRGB8888 => TextureFormat::Xrgb8888,
            format => unreachable!(
                "advertised DMA-BUF format {format:#010x} has no texture format mapping"
            ),
        };
        Ok(ImportedTexture {
            image: Rc::new(Image::import_texture(&self.vulkan, buffer)?),
            format,
        })
    }

    pub fn discard_new_scanout(&mut self, ids: [RenderTargetId; 2]) {
        for id in ids {
            assert_ne!(
                self.in_flight(),
                Some(id),
                "cannot discard a new scanout buffer while the GPU is writing to it"
            );
            self.targets.remove(&id);
        }
    }

    /// Replace an idle scanout pair while retaining its scheduler IDs and orientation.
    pub fn replace_scanout(&mut self, ids: [RenderTargetId; 2], pair: ScanoutPair) -> [u32; 2] {
        assert!(
            self.in_flight.is_none(),
            "cannot replace scanout pair {ids:?} while GPU work is pending"
        );
        let rotation = self.rotation(ids[0]);
        self.targets.extend(ids.into_iter().zip(pair.0));
        self.orient_scanout(ids, rotation)
    }

    pub fn rotation(&self, id: RenderTargetId) -> Rotation {
        self.targets
            .get(&id)
            .unwrap_or_else(|| panic!("cannot read rotation of unregistered target {id:?}"))
            .rotation
    }

    /// Set the transform for future submissions. In-flight readbacks retain their rotation.
    pub fn orient_scanout(&mut self, ids: [RenderTargetId; 2], rotation: Rotation) -> [u32; 2] {
        for id in ids {
            self.invalidate(id);
            self.targets
                .get_mut(&id)
                .expect("each scanout buffer remains registered after its history is invalidated")
                .rotation = rotation;
        }
        self.targets[&ids[0]].logical_extent()
    }

    pub fn validate_viewport(&self, [width, height]: [u32; 2]) -> Result<()> {
        let limits = self.vulkan.limits;
        let bytes = byte_len(width, height)?;
        if width > limits.max_framebuffer_width
            || height > limits.max_framebuffer_height
            || width.max(height) > limits.max_image_dimension2_d
            || bytes as u64 > self.vulkan.max_allocation_size
        {
            return Err("viewport exceeds GPU limits".into());
        }
        Ok(())
    }

    /// Each allocation starts with no known pixels, even at an existing size.
    pub fn create_offscreen(&mut self, [width, height]: [u32; 2]) -> Result<RenderTargetId> {
        let target = RenderTarget::new(&self.vulkan, vk::Extent2D { width, height }, None)?;
        let id = RenderTargetId::Offscreen(self.next_target);
        self.next_target += 1;
        self.targets.insert(id, target);
        Ok(id)
    }

    /// A standalone sprite keeps alpha through compositing and SHM readback.
    pub fn create_transparent_offscreen(&mut self, size: [u32; 2]) -> Result<RenderTargetId> {
        let id = self.create_offscreen(size)?;
        self.targets
            .get_mut(&id)
            .expect("new offscreen target must still be registered when enabling alpha readback")
            .transparent = true;
        Ok(id)
    }

    pub fn remove_offscreen(&mut self, id: RenderTargetId) {
        assert!(
            id.is_offscreen(),
            "cannot remove scanout target {id:?} as an offscreen image"
        );
        assert_ne!(
            self.in_flight(),
            Some(id),
            "cannot remove an offscreen image while the GPU is writing to it"
        );
        self.targets.remove(&id);
    }

    pub fn prepare_shaders(&mut self, shaders: &[ShaderSource]) -> Result<PendingShaders<'_>> {
        assert!(
            self.in_flight.is_none(),
            "cannot replace shader pipelines while a submitted frame can still use them"
        );
        if shaders.len() > MAX_CUSTOM_SHADERS {
            return Err("renderer custom shader limit exceeded".into());
        }
        let mut next = PendingShaders {
            renderer: self,
            custom: Vec::with_capacity(shaders.len()),
        };
        for source in shaders {
            let pipeline = next.renderer.custom_pipeline(source)?;
            next.custom.push(pipeline);
        }
        Ok(next)
    }

    pub fn register_shader(&mut self, shader: &ShaderSource) -> Result<ShaderId> {
        if self.pipelines.len() > MAX_CUSTOM_SHADERS {
            return Err("renderer custom shader limit exceeded".into());
        }
        let id = ShaderId::custom(self.pipelines.len() - 1);
        let pipeline = self.custom_pipeline(shader)?;
        self.pipelines.push(pipeline);
        Ok(id)
    }

    fn custom_pipeline(&mut self, shader: &ShaderSource) -> Result<Pipeline> {
        self.create_pipeline(
            shader
                .vertex_spirv
                .unwrap_or(include_bytes!(concat!(env!("OUT_DIR"), "/vertex.spv"))),
            &shader.fragment_spirv,
            shader.vertex_spirv.is_none(),
            shader.uses_time || shader.vertex_spirv.is_some(),
        )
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
            .command_buffer_count(commands::replay::BUFFER_COUNT);
        self.commands = commands::replay::Recordings::new(unsafe {
            device.allocate_command_buffers(&allocate_info)?
        });
        self.fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None)? };
        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::NEAREST)
            .min_filter(vk::Filter::LINEAR)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            // Allow minification while keeping the nearest mip at level zero.
            .max_lod(0.25);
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
        // Debug overlays can add white, and one blur item can use two images.
        let sets = MAX_DRAW_ITEMS as u32 + 2 + commands::replay::EXTRA_SETS;
        let pool_sizes = [
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(sets),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLER)
                .descriptor_count(sets),
        ];
        self.descriptor_pool = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(sets)
                    .pool_sizes(&pool_sizes),
                None,
            )?
        };
        let standard = self.create_pipeline(
            include_bytes!(concat!(env!("OUT_DIR"), "/vertex.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/fragment.spv")),
            true,
            false,
        )?;
        self.pipelines.push(standard);
        self.blur_pipeline = self
            .create_pipeline(
                include_bytes!(concat!(env!("OUT_DIR"), "/vertex.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/blur.spv")),
                true,
                false,
            )?
            .handle;
        Ok(())
    }

    /// Invalidate composition history without changing image ownership or layout.
    pub fn invalidate(&mut self, id: RenderTargetId) {
        if let Some(job) = self.in_flight.as_mut().filter(|s| s.target == id) {
            job.content = None;
        }
        self.targets
            .get_mut(&id)
            .unwrap_or_else(|| {
                panic!("cannot invalidate composition history for unregistered target {id:?}")
            })
            .content = None;
    }

    pub fn displays(&self, target: RenderTargetId, revision: Revision) -> bool {
        self.targets
            .get(&target)
            .unwrap_or_else(|| {
                panic!("cannot check the displayed revision of unregistered target {target:?}")
            })
            .content
            .as_ref()
            .is_some_and(|c| c.revision == revision && c.marks.is_empty())
    }

    pub fn render(&mut self, frame: Frame<'_>, time: f32) -> Result<()> {
        self.submit(frame, time, None)
    }

    /// The destination is an imported XRGB8888 buffer negotiated for transfer.
    pub fn render_to_dmabuf(
        &mut self,
        frame: Frame<'_>,
        time: f32,
        destination: TextureRef,
        rects: &[[u32; 4]],
    ) -> Result<()> {
        let id = frame.id;
        assert!(
            id.is_offscreen(),
            "DMA-BUF capture requires an offscreen source, got {id:?}"
        );
        let target = self
            .targets
            .get(&id)
            .ok_or_else(|| format!("DMA-BUF capture source {id:?} is no longer registered"))?;
        let regions = Region::checked(rects, target.logical_extent())?;
        self.submit(frame, time, Some(CopyTo::Dmabuf(destination, regions)))
    }

    /// Read half-open logical rectangles, or the entire image when omitted.
    pub fn read_regions(
        &mut self,
        frame: Frame<'_>,
        time: f32,
        rects: Option<&[[u32; 4]]>,
    ) -> Result<()> {
        let id = frame.id;
        let target = self
            .targets
            .get(&id)
            .ok_or_else(|| format!("readback source {id:?} is no longer registered"))?;
        let extent = target.logical_extent();
        let regions = match rects {
            Some(rects) => Region::checked(rects, extent)?,
            None => Region::full(extent),
        };
        let len = regions.byte_len();
        if !target.readable {
            return Err("scanout capture was not enabled".into());
        }
        let buffer = match self.readback_buffers.remove(&len) {
            Some(buffer) => buffer,
            None => Buffer::new(&self.vulkan, len, vk::BufferUsageFlags::TRANSFER_DST)?,
        };
        let readback = Readback {
            transparent: target.transparent,
            rotation: target.rotation,
            regions,
            frame_id: self.next_frame_id,
            buffer,
        };
        self.submit(frame, time, Some(CopyTo::Host(readback)))
    }

    /// Synchronous offscreen verification. Pixels are tightly packed sRGB BGRA8.
    /// Only this standalone verification path waits synchronously.
    pub fn render_offscreen(
        &mut self,
        source: &mut Composition,
        id: RenderTargetId,
        items: &[DrawItem],
        time: f32,
    ) -> Result<Vec<u8>> {
        if self.vulkan.display.is_some() {
            return Err("cannot read back externally owned scanout images".into());
        }
        let frame = self.prepare(source, id, items, None);
        self.read_regions(frame, time, None)?;
        self.wait_for_submission()?;
        let readback = self
            .complete()
            .readback
            .expect("offscreen host copy completed without a readback buffer");
        self.with_readback(readback, |_, parts| parts[0].1.to_vec())
    }

    /// The descriptor map contains only images actually used by this submission.
    pub fn uploading(&self, texture: &TextureRef) -> bool {
        self.in_flight.as_ref().is_some_and(|job| {
            texture.upload_pending() && job.samples.slots.contains_key(&texture.image.view)
        })
    }

    pub fn in_flight(&self) -> Option<RenderTargetId> {
        self.in_flight.as_ref().map(|s| s.target)
    }

    pub fn submitted_at(&self) -> std::time::Instant {
        self.in_flight
            .as_ref()
            .expect("frame scheduling requested a timestamp with no GPU submission pending")
            .submitted_at
    }

    pub fn timing(&self) -> Option<SubmissionTime> {
        self.timing
    }

    pub fn enable_timing(&mut self) -> Result<()> {
        assert!(
            self.in_flight.is_none(),
            "cannot enable timing while a submitted frame is pending"
        );
        if self.vulkan.timestamp_bits > 0 && self.timestamps.is_none() {
            let info = vk::QueryPoolCreateInfo::default()
                .query_type(vk::QueryType::TIMESTAMP)
                .query_count(2);
            self.timestamps = Some(unsafe { self.vulkan.device.create_query_pool(&info, None)? });
        }
        self.timing = Some(SubmissionTime::default());
        Ok(())
    }

    pub fn disable_timing(&mut self) {
        assert!(
            self.in_flight.is_none(),
            "cannot disable timing while the pending frame may still use timestamp queries"
        );
        // Cached command buffers can still reference the pool.
        self.timing = None;
    }

    fn active_timestamps(&self) -> Option<vk::QueryPool> {
        self.timing.and(self.timestamps)
    }

    pub fn poll_completion(&mut self) -> Result<Option<CompletedFrame>> {
        if self.in_flight.is_some() && self.fence_ready()? {
            let mut completed = self.complete();
            if let Some(pool) = self.active_timestamps() {
                let mut ticks = [0u64; 2];
                // The fence has signalled. Never wait on a diagnostic query.
                match unsafe {
                    self.vulkan.device.get_query_pool_results(
                        pool,
                        0,
                        &mut ticks,
                        vk::QueryResultFlags::TYPE_64,
                    )
                } {
                    Ok(()) => {
                        let mask = u64::MAX >> (64 - self.vulkan.timestamp_bits);
                        let elapsed = ticks[1].wrapping_sub(ticks[0]) & mask;
                        completed.gpu_time = Some(Duration::from_nanos(
                            (elapsed as f64 * self.vulkan.limits.timestamp_period as f64).round()
                                as u64,
                        ));
                    }
                    Err(vk::Result::NOT_READY) => (),
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(Some(completed))
        } else {
            Ok(None)
        }
    }

    // Keep one unsubmitted or retired buffer within the renderer's spare budget.
    fn recycle_upload(&self, upload: Option<Upload>) {
        if let Some(Upload { buffer, .. }) = upload
            && buffer.allocation_size() <= 4 * 1024 * 1024
        {
            self.spare_staging.set(Some(buffer));
        }
    }

    fn complete(&mut self) -> CompletedFrame {
        let submission = self
            .in_flight
            .take()
            .expect("GPU completion must consume a pending frame exactly once");
        let target = self.targets.get_mut(&submission.target).unwrap_or_else(|| {
            panic!(
                "render target {:?} was removed before GPU completion",
                submission.target
            )
        });
        target.content = submission.content;
        for texture in &submission.samples.textures {
            if let TextureSource::Shm(staging) = &texture.source {
                self.recycle_upload(staging.take());
            }
        }
        CompletedFrame {
            submitted_at: submission.submitted_at,
            gpu_time: None,
            target: submission.target,
            readback: match submission.copy {
                Some(CopyTo::Host(readback)) => Some(readback),
                _ => None,
            },
        }
    }

    /// Borrow opaque upright pixels directly. Rotate or convert alpha when requested.
    pub fn with_readback<T>(
        &mut self,
        mut frame: Readback,
        consume: impl FnOnce(u64, &[([u32; 4], Cow<'_, [u8]>)]) -> T,
    ) -> Result<T> {
        if !frame.buffer.belongs_to(&self.vulkan) {
            return Err("readback belongs to another renderer".into());
        }
        let result = frame.buffer.read(|mut pixels| {
            let parts: SmallVec<[_; 1]> = frame
                .regions
                .iter()
                .map(|area| {
                    let (part, rest) = pixels.split_at(area.pixels() as usize * 4);
                    pixels = rest;
                    let [x, _, r, _] = area.0;
                    let mut pixels = frame.rotation.upright((r - x) as usize, part);
                    if frame.transparent {
                        premultiply_srgb(pixels.to_mut());
                    }
                    (area.0, pixels)
                })
                .collect();
            consume(frame.frame_id, &parts)
        });
        const MAX_CACHED_READBACK_BUFFERS: usize = 4;
        if self.readback_buffers.len() < MAX_CACHED_READBACK_BUFFERS
            || self.readback_buffers.contains_key(&frame.buffer.len)
        {
            self.readback_buffers.insert(frame.buffer.len, frame.buffer);
        }
        result
    }
}

// Vulkan encodes linear premultiplied RGB into the sRGB target. Wayland ARGB
// requires premultiplication after the transfer function instead.
fn premultiply_srgb(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        if alpha == 255 || alpha == 0 {
            continue;
        }
        let a = f32::from(alpha) / 255.;
        for c in &mut pixel[..3] {
            let s = f32::from(*c) / 255.;
            let linear = if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
            let straight = (linear / a).min(1.);
            let encoded = if straight <= 0.0031308 {
                straight * 12.92
            } else {
                1.055 * straight.powf(1. / 2.4) - 0.055
            };
            *c = (encoded * f32::from(alpha)).round() as u8;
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
                // Blur scratch images are owned by the renderer, outside Submission.
                std::mem::forget(std::mem::take(&mut self.backdrop));
                return;
            }
        }
        if self.in_flight.is_some() {
            self.complete();
        }
        let device = &self.vulkan.device;
        unsafe {
            if let Some(pool) = self.timestamps {
                device.destroy_query_pool(pool, None);
            }
            device.destroy_command_pool(self.command_pool, None);
            device.destroy_fence(self.fence, None);
            device.destroy_descriptor_pool(self.descriptor_pool, None);
            device.destroy_pipeline(self.blur_pipeline, None);
            for pipeline in self.pipelines.drain(..) {
                device.destroy_pipeline(pipeline.handle, None);
            }
            device.destroy_pipeline_layout(self.pipeline_layout, None);
            device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
            device.destroy_sampler(self.sampler, None);
        }
    }
}

#[test]
#[ignore = "requires Vulkan"]
fn replay_overwrites_the_previous_texture_and_respects_uv_changes() -> Result<()> {
    use TextureFormat::Argb8888Premultiplied as Argb;
    let mut gpu = Renderer::new(2, 1, None)?;
    gpu.enable_timing()?;
    let target = RenderTargetId::FIRST;
    let mut scene = Composition::default();
    let mut pixels = [255, 0, 0, 255, 0, 255, 0, 255];
    let a = gpu.upload_texture(2, 1, Argb, &pixels)?;
    let b = gpu.upload_texture(2, 1, Argb, &[255; 8])?;
    let [mut a, mut b] = [a, b].map(|t| [DrawItem::new([0., 0., 2., 1.], Content::Texture(t, 1.))]);

    gpu.render_offscreen(&mut scene, target, &a, 0.)?;
    for flip in [false, true] {
        if flip {
            a[0].uv.rotate_left(2);
            b[0].uv.rotate_left(2);
            pixels.rotate_left(4);
        }
        // First B restores the attachment layout. Then record A, B and replay A over white.
        for (items, replayed) in [(&b, false), (&a, false), (&b, false), (&a, true)] {
            gpu.render(gpu.prepare(&mut scene, target, items, None), 0.)?;
            gpu.wait_for_submission()?;
            gpu.complete();
            let timing = gpu.timing().expect("timing enabled");
            assert_eq!(timing.replayed, replayed, "flip={flip}");
        }
        // A fresh draw during readback would hide a skipped or stale replay.
        let actual = gpu.render_offscreen(&mut scene, target, &a, 0.)?;
        assert_eq!(gpu.timing().expect("timing enabled").redraw_pixels, 0);
        assert_eq!(actual, pixels);
    }
    Ok(())
}
