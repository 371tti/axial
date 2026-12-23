mod commands;
mod completion;
mod damage;
mod device;
mod resource;
mod shader;

pub use damage::{Composition, Frame, Occlusion, Revision};

use ash::vk;
use damage::Region;
use device::{DrmDevice, Target, Vulkan};
use resource::{Buffer, Image};
use smallvec::{SmallVec, smallvec};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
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

type Upload = (Buffer, SmallVec<[vk::BufferImageCopy; 1]>);

pub struct Texture {
    image: Rc<Image>,
    format: TextureFormat,
    staging: RefCell<Option<Upload>>,
    history: damage::History,
    // Holds the client's buffer lease until the last GPU submission retires.
    dmabuf: Option<Arc<dyn AsFd>>,
    explicit_sync: bool,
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
            staging: RefCell::new(None),
            history: previous
                .filter(|(old, _)| {
                    old.image.extent == self.image.extent && old.format == self.format
                })
                .map(|(old, rects)| old.history.next(damage::Region::new(rects)))
                .unwrap_or_default(),
            dmabuf: Some(lease),
            explicit_sync,
        })
    }
}

pub type TextureRef = Rc<Texture>;

#[derive(PartialEq)]
pub enum Content<T = TextureRef> {
    Solid([f32; 4]),
    Decoration(Decoration),
    Texture(T, f32),
    /// Disjoint rectangles in logical output pixels, sampled from one snapshot.
    Blur(Rc<[[f32; 4]]>),
}

/// A finite transition between two linear, premultiplied guide colors.
/// Progress always runs forward. Amount may reverse from an interrupted value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decoration {
    pub base: [f32; 4],
    pub accent: [f32; 4],
    pub progress: f32,
    pub motion_progress: f32,
    pub amount: f32,
    pub active: bool,
}

impl Decoration {
    pub fn solid(color: [f32; 4]) -> Self {
        Self {
            base: color,
            accent: color,
            progress: 1.,
            motion_progress: 1.,
            amount: 1.,
            active: true,
        }
    }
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

#[derive(Clone, Copy, Debug, PartialEq)]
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub from: [f32; 4],
    pub easing: BezierSample,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedClip<T = f32> {
    /// Shared clipping bounds in unrotated output pixels.
    pub frame: [T; 4],
    /// Screen radii in row order (top left, top right, bottom left, bottom right).
    pub corners: [f32; 4],
}

#[derive(PartialEq)]
pub struct DrawItem<T = TextureRef> {
    pub rect: [f32; 4],
    pub transition: Option<Transition>,
    pub uv: [[f32; 2]; 4],
    pub content: Content<T>,
    pub clip: Option<RoundedClip>,
    pub shader: ShaderId,
    pub parameters: [f32; 4],
}

pub const FULL_UV: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];

impl DrawItem {
    /// Crop in logical surface coordinates. Extend the last texel up to
    /// `end` without sampling outside a transformed wp_viewport source.
    pub fn crop(&mut self, first: [f64; 2], last: [f64; 2], end: [f64; 2]) {
        let Content::Texture(texture, _) = &self.content else {
            unreachable!("only textures have a source rectangle");
        };
        let [tl, tr, _, bl] = self.uv;
        let uv = |x: f64, y: f64| {
            [0, 1].map(|i| tl[i] + (tr[i] - tl[i]) * x as f32 + (bl[i] - tl[i]) * y as f32)
        };
        let a = uv(first[0], first[1]);
        let b = uv(last[0], last[1]);
        self.uv = [
            a,
            uv(end[0], first[1]),
            uv(end[0], end[1]),
            uv(first[0], end[1]),
        ];
        // Clamp to texel centers so linear filtering cannot bleed across the crop.
        for (i, n) in texture.size().into_iter().enumerate() {
            let inset = (0.5 / n as f32).min((b[i] - a[i]).abs() * 0.5);
            self.parameters[i] = a[i].min(b[i]) + inset;
            self.parameters[i + 2] = a[i].max(b[i]) - inset;
        }
    }

    pub fn new(rect: [f32; 4], content: Content) -> Self {
        Self {
            rect,
            content,
            clip: None,
            uv: FULL_UV,
            transition: None,
            shader: ShaderId::DEFAULT,
            parameters: [0.; 4],
        }
    }
}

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
    Host(Buffer, Region),
    Dmabuf(TextureRef, Region),
}

struct Submission {
    revision: Option<Revision>,
    marks: Option<Rc<[DrawItem]>>,
    target: RenderTargetId,
    // Keep even the target alive if a stuck submission has to be abandoned at shutdown.
    _image: Rc<Image>,
    textures: Vec<TextureRef>,
    readback: Option<Readback>,
    sync_semaphores: Vec<vk::Semaphore>,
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
                    Self::Normal => unreachable!(),
                };
                dst.copy_from_slice(&pixels[i * 4..][..4]);
            }
        }
        result.into()
    }
}

impl RenderTarget {
    fn new(gpu: &Rc<Vulkan>, extent: vk::Extent2D, buffer: Option<DmabufInfo>) -> Result<Self> {
        Ok(Self {
            image: Rc::new(Image::target(gpu, extent, buffer)?),
            rotation: Rotation::Normal,
            revision: None,
            marks: None,
            layout: vk::ImageLayout::UNDEFINED,
        })
    }

    // Session damage, destination damage and requests sharing a readback
    // can overlap. Normalize them once before issuing either kind of copy.
    fn capture_regions(&self, rects: &[[u32; 4]]) -> Result<Region> {
        let size = self.logical_extent();
        if rects.is_empty()
            || rects
                .iter()
                .any(|&[x, y, r, b]| x >= r || y >= b || r > size.width || b > size.height)
        {
            return Err("invalid capture region".into());
        }
        Ok(Region::new(rects))
    }

    fn logical_extent(&self) -> vk::Extent2D {
        let vk::Extent3D { width, height, .. } = self.image.extent;
        match self.rotation {
            Rotation::Clockwise | Rotation::Counterclockwise => vk::Extent2D {
                width: height,
                height: width,
            },
            _ => vk::Extent2D { width, height },
        }
    }
}

struct RenderTarget {
    revision: Option<Revision>,
    // Only this image needs to erase its previous diagnostic overlay.
    marks: Option<Rc<[DrawItem]>>,
    rotation: Rotation,
    image: Rc<Image>,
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
    descriptor_set_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    sampler: vk::Sampler,
    white_texture: TextureRef,
    backdrop: Option<TextureRef>,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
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
    pub redraw_pixels: u64,
    pub damage_rects: usize,
    pub redraw_rects: usize,
    pub draw_calls: usize,
    pub full_redraw: Option<&'static str>,
    pub upload_bytes: u64,
    pub copy_bytes: u64,
    pub submitted: Duration,
}

/// A failed host copy does not invalidate a completed presentation target.
pub struct CompletedFrame {
    pub gpu_time: Option<Duration>,
    pub target: RenderTargetId,
    pub readback: Option<Readback>,
}

/// Completed GPU buffer. Keep it separate from the next submission until consumed.
pub struct Readback {
    rotation: Rotation,
    regions: Region,
    frame_id: u64,
    buffer: Buffer,
}

/// Pixels captured from a completed render submission, in tightly packed sRGB BGRA8 order.
pub struct FrameReadback {
    pub frame_id: u64,
    pub pixels: Vec<u8>,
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
    pub fn staged_bytes(&self) -> u64 {
        self.staging
            .borrow()
            .as_ref()
            .map_or(0, |(b, _)| b.len as u64)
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
        let staging = Buffer::stage(vulkan, spare, len, fill)?;
        Ok(Rc::new(Self {
            image: Rc::new(image),
            format,
            staging: RefCell::new(Some((
                staging,
                smallvec![commands::copy_region(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                })],
            ))),
            history: Default::default(),
            dmabuf: None,
            explicit_sync: false,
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
        capture: bool,
    ) -> Result<Self> {
        if !matches!(&format.to_le_bytes(), b"AR24" | b"XR24") || modifiers.is_empty() {
            return Err("KMS must supply AR24 or XR24 and explicit DRM modifiers".into());
        }
        byte_len(width, height)?;
        let extent = vk::Extent2D { width, height };
        let vulkan = Vulkan::new(
            Target::Scanout(DrmDevice {
                major: drm_major,
                minor: drm_minor,
                format,
                modifiers,
                capture,
            }),
            extent,
        )?;
        Ok(Self { vulkan, extent })
    }

    pub fn modifiers(&self) -> &[u64] {
        &self
            .vulkan
            .scanout
            .as_ref()
            .expect("scanout negotiation provides modifiers")
            .modifiers
    }

    pub fn bind(self, [first, second]: [DmabufInfo; 2]) -> Result<Renderer> {
        if first.modifier != second.modifier || first.size != second.size {
            return Err("scanout buffers must have a common extent and modifier".into());
        }
        Renderer::new_inner(self.vulkan, self.extent, [Some(first), Some(second)])
    }
}

impl Renderer {
    pub fn new(width: u32, height: u32, render_node: Option<&std::path::Path>) -> Result<Self> {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let mut requested = None;
        if let Some(path) = render_node {
            let info = path
                .metadata()
                .map_err(|err| format!("{}: {err}", path.display()))?;
            if !info.file_type().is_char_device() {
                return Err(format!("{} is not a DRM render node", path.display()).into());
            }
            let dev = info.rdev();
            requested = Some((nix::libc::major(dev), nix::libc::minor(dev)));
        }
        byte_len(width, height)?;
        let extent = vk::Extent2D { width, height };
        Self::new_inner(
            Vulkan::new(Target::Offscreen(requested), extent)?,
            extent,
            [None, None],
        )
    }

    fn new_inner(
        vulkan: Rc<Vulkan>,
        extent: vk::Extent2D,
        buffers: [Option<DmabufInfo>; 2],
    ) -> Result<Self> {
        let [first, second] = buffers.map(|buffer| RenderTarget::new(&vulkan, extent, buffer));
        let mut renderer = Self {
            shader_epoch: 0,
            targets: HashMap::from([
                (RenderTargetId::FIRST, first?),
                (RenderTargetId::SECOND, second?),
            ]),
            next_target: 2,
            pipeline_layout: vk::PipelineLayout::null(),
            pipelines: Vec::new(),
            descriptor_set_layout: vk::DescriptorSetLayout::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            sampler: vk::Sampler::null(),
            backdrop: None,
            white_texture: Texture::new(&vulkan, None, 1, 1, TextureFormat::Xrgb8888, |dest| {
                Ok(dest.write_copy_of_slice(&[255; 4]))
            })?,
            command_pool: vk::CommandPool::null(),
            command_buffer: vk::CommandBuffer::null(),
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

    /// Reuse the image only when the previous upload completed and no other
    /// consumer (including an in-flight draw or closing animation) holds it.
    pub fn upload_shm(
        &self,
        width: u32,
        height: u32,
        format: TextureFormat,
        previous: Option<(&mut TextureRef, &[[u32; 4]])>,
        fill: impl for<'a> FnOnce(&[[u32; 4]], &'a mut [MaybeUninit<u8>]) -> Result<&'a mut [u8]>,
    ) -> Result<TextureRef> {
        let spare = self.spare_staging.take();
        let full = [0, 0, width, height];
        let Some((old, rects)) = previous.filter(|(t, rects)| {
            t.size() == [width, height]
                && t.format == format
                && *rects != [full]
                && t.image.belongs_to(&self.vulkan)
        }) else {
            return Texture::new(&self.vulkan, spare, width, height, format, |dst| {
                fill(&[full], dst)
            });
        };
        if rects.is_empty()
            || rects
                .iter()
                .any(|&[x, y, r, b]| x >= r || y >= b || r > width || b > height)
        {
            return Err("invalid SHM damage".into());
        }
        let damage = damage::Region::new(rects);
        if let Some(texture) = Rc::get_mut(old)
            && texture.dmabuf.is_none()
            && texture.staging.get_mut().is_none()
        {
            // All rectangles are disjoint and inside the validated BGRA8 image.
            // Pack them in the same order on both sides of a single upload.
            let mut len = 0;
            let regions = damage
                .iter()
                .map(|area| {
                    let rect = area.rect();
                    let region = commands::copy_region(vk::Extent3D {
                        width: rect.extent.width,
                        height: rect.extent.height,
                        depth: 1,
                    })
                    .image_offset(vk::Offset3D {
                        x: rect.offset.x,
                        y: rect.offset.y,
                        z: 0,
                    })
                    .buffer_offset(len);
                    len += area.pixels() * 4;
                    region
                })
                .collect();
            let staging = Buffer::stage(&self.vulkan, spare, len as usize, |dst| {
                fill(&damage.0, dst)
            })?;
            texture.staging.replace(Some((staging, regions)));
            texture.history.advance(damage);
            Ok(old.clone())
        } else {
            let mut next = Texture::new(&self.vulkan, spare, width, height, format, |dst| {
                fill(&[full], dst)
            })?;
            Rc::get_mut(&mut next).expect("fresh texture").history = old.history.next(damage);
            Ok(next)
        }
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

    pub fn supports_backdrop(&self) -> bool {
        self.vulkan.scanout.as_ref().is_none_or(|s| s.capture)
    }

    /// Modifiers negotiated for physical scanout targets on this device.
    pub fn scanout_modifiers(&self) -> &[u64] {
        self.vulkan
            .scanout
            .as_ref()
            .map_or(&[], |scanout| scanout.modifiers.as_slice())
    }

    /// Add another double-buffered physical output using the device's negotiated DRM format.
    pub fn add_scanout(&mut self, buffers: [DmabufInfo; 2]) -> Result<[RenderTargetId; 2]> {
        let ids = [self.next_target, self.next_target + 1].map(RenderTargetId::Output);
        self.bind_scanout(ids, buffers)?;
        self.next_target += 2;
        Ok(ids)
    }

    fn bind_scanout(&mut self, ids: [RenderTargetId; 2], buffers: [DmabufInfo; 2]) -> Result<()> {
        let [first, second] = &buffers;
        if self.vulkan.scanout.is_none() {
            return Err("renderer was not created for physical scanout".into());
        }
        if first.modifier != second.modifier || first.size != second.size {
            return Err("scanout buffers must have a common extent and modifier".into());
        }
        let [width, height] = first.size;
        byte_len(width, height)?;
        if width.max(height) > self.vulkan.limits.max_image_dimension2_d
            || width
                > self.vulkan.limits.max_viewport_dimensions[0]
                    .min(self.vulkan.limits.max_framebuffer_width)
            || height
                > self.vulkan.limits.max_viewport_dimensions[1]
                    .min(self.vulkan.limits.max_framebuffer_height)
        {
            return Err("scanout extent exceeds Vulkan device limits".into());
        }

        let extent = vk::Extent2D { width, height };
        let [first, second] =
            buffers.map(|buffer| RenderTarget::new(&self.vulkan, extent, Some(buffer)));
        self.targets.extend(ids.into_iter().zip([first?, second?]));
        Ok(())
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
            _ => unreachable!("only ARGB8888 and XRGB8888 are advertised"),
        };
        Ok(ImportedTexture {
            image: Rc::new(Image::import_texture(&self.vulkan, buffer)?),
            format,
        })
    }

    /// Replace an idle scanout pair while retaining its scheduler IDs and orientation.
    pub fn replace_scanout(
        &mut self,
        ids: [RenderTargetId; 2],
        buffers: [DmabufInfo; 2],
    ) -> Result<[u32; 2]> {
        assert!(self.in_flight.is_none());
        let rotation = self.targets[&ids[0]].rotation;
        self.bind_scanout(ids, buffers)?;
        Ok(self.orient_scanout(ids, rotation))
    }

    /// Roll back a new pair before publishing it to the frame scheduler.
    pub fn discard_new_scanout(&mut self, ids: [RenderTargetId; 2]) {
        for id in ids {
            self.targets.remove(&id);
        }
    }

    pub fn rotation(&self, id: RenderTargetId) -> Rotation {
        self.targets[&id].rotation
    }

    /// Set the transform for future submissions. In-flight readbacks retain their rotation.
    pub fn orient_scanout(&mut self, ids: [RenderTargetId; 2], rotation: Rotation) -> [u32; 2] {
        for id in ids {
            let target = self.targets.get_mut(&id).expect("scanout target");
            target.revision = None;
            target.rotation = rotation;
        }
        let size = self.targets[&ids[0]].logical_extent();
        [size.width, size.height]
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

    pub fn remove_offscreen(&mut self, id: RenderTargetId) {
        assert!(id.is_offscreen() && self.in_flight() != Some(id));
        self.targets.remove(&id);
    }

    pub fn prepare_shaders(&mut self, shaders: &[ShaderSource]) -> Result<PendingShaders<'_>> {
        assert!(self.in_flight.is_none());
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
        let id = ShaderId(self.pipelines.len());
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
            .command_buffer_count(1);
        self.command_buffer = unsafe { device.allocate_command_buffers(&allocate_info)?[0] };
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
        // The built-in overlay shares a single white texture, even if every
        // scene item already uses a distinct image.
        let sets = MAX_DRAW_ITEMS as u32 + 1;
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
        Ok(())
    }

    /// Invalidate composition history without changing image ownership or layout.
    pub fn invalidate(&mut self, id: RenderTargetId) {
        if let Some(job) = self.in_flight.as_mut().filter(|s| s.target == id) {
            job.revision = None;
        }
        self.targets
            .get_mut(&id)
            .expect("registered target")
            .revision = None;
    }

    pub fn render(&mut self, frame: Frame<'_>, time: f32) -> Result<()> {
        self.submit(frame, time, None).map(|_| ())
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
        assert!(id.is_offscreen());
        let regions = self.targets[&id].capture_regions(rects)?;
        self.submit(frame, time, Some(CopyTo::Dmabuf(destination, regions)))
            .map(|_| ())
    }

    /// Read half-open logical rectangles, or the entire image when omitted.
    pub fn read_regions(
        &mut self,
        frame: Frame<'_>,
        time: f32,
        rects: Option<&[[u32; 4]]>,
    ) -> Result<u64> {
        let id = frame.id;
        let target = self
            .targets
            .get(&id)
            .ok_or("render target is not enabled")?;
        let extent = target.logical_extent();
        let regions =
            target.capture_regions(rects.unwrap_or(&[[0, 0, extent.width, extent.height]]))?;
        let len = regions.iter().map(|area| area.pixels() as usize * 4).sum();
        if !id.is_offscreen() && self.vulkan.scanout.as_ref().is_some_and(|s| !s.capture) {
            return Err("scanout capture was not enabled".into());
        }
        let buffer = match self.readback_buffers.remove(&len) {
            Some(buffer) => buffer,
            None => Buffer::new(&self.vulkan, len, vk::BufferUsageFlags::TRANSFER_DST)?,
        };
        self.submit(frame, time, Some(CopyTo::Host(buffer, regions)))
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
        if self.vulkan.scanout.is_some() {
            return Err("cannot read back externally owned scanout images".into());
        }
        let frame = source.prepare(self, id, items, None);
        self.read_regions(frame, time, None)?;
        self.wait_for_submission()?;
        let readback = self
            .complete()
            .readback
            .expect("offscreen submission requested readback");
        self.with_readback(readback, |_, parts| parts[0].1.to_vec())
    }

    pub fn in_flight(&self) -> Option<RenderTargetId> {
        self.in_flight.as_ref().map(|s| s.target)
    }

    pub fn timing(&self) -> Option<SubmissionTime> {
        self.timing
    }

    pub fn enable_timing(&mut self) -> Result<()> {
        if self.vulkan.timestamp_bits > 0 && self.timestamps.is_none() {
            let info = vk::QueryPoolCreateInfo::default()
                .query_type(vk::QueryType::TIMESTAMP)
                .query_count(2);
            self.timestamps = Some(unsafe { self.vulkan.device.create_query_pool(&info, None)? });
        }
        self.timing = Some(SubmissionTime::default());
        Ok(())
    }

    pub fn poll_completion(&mut self) -> Result<Option<CompletedFrame>> {
        if self.in_flight.is_some() && self.fence_ready()? {
            let mut completed = self.complete();
            if let Some(pool) = self.timestamps {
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

    fn complete(&mut self) -> CompletedFrame {
        let submission = self
            .in_flight
            .take()
            .expect("completion requires a pending submission");
        let target = self
            .targets
            .get_mut(&submission.target)
            .expect("pending target");
        target.revision = submission.revision;
        target.marks = submission.marks;
        // Retain one completed upload within the renderer-owned memory budget.
        const MAX_SPARE_STAGING_BYTES: u64 = 4 * 1024 * 1024;
        for texture in &submission.textures {
            if let Some((buffer, _)) = texture.staging.take()
                && buffer.allocation_size() <= MAX_SPARE_STAGING_BYTES
            {
                self.spare_staging.set(Some(buffer));
            }
        }
        for semaphore in &submission.sync_semaphores {
            unsafe { self.vulkan.device.destroy_semaphore(*semaphore, None) };
        }
        CompletedFrame {
            gpu_time: None,
            target: submission.target,
            readback: submission.readback,
        }
    }

    /// Borrow the upright composition. Only rotated targets require a copy.
    pub fn with_readback<T>(
        &mut self,
        frame: Readback,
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
                    (area.0, frame.rotation.upright((r - x) as usize, part))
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
            for pipeline in self.pipelines.drain(..) {
                device.destroy_pipeline(pipeline.handle, None);
            }
            device.destroy_pipeline_layout(self.pipeline_layout, None);
            device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
            device.destroy_sampler(self.sampler, None);
        }
    }
}
