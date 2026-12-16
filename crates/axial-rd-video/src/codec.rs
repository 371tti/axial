use crate::gpu::{COLOR, Gpu};
use anyhow::{Context, Result, ensure};
use ash::{
    khr,
    vk::{self, TaggedStructure, native::*},
};

const NV12: vk::Format = vk::Format::G8_B8R8_2PLANE_420_UNORM;
pub const CAPACITY: u64 = 4 << 20;
pub enum Mode {
    Encode,
    Decode,
    Probe,
}
pub struct Codec {
    pub size: vk::Extent2D,
    pub picture: vk::VideoPictureResourceInfoKHR<'static>,
    pub image: vk::Image,
    pub separate_dpb: Option<(vk::Image, vk::VideoPictureResourceInfoKHR<'static>)>,
    pub stream: vk::Buffer,
    pub memory: vk::DeviceMemory,
    pub packed: vk::Buffer,
    pub align: u64,
    pub first: bool,
}

impl Codec {
    pub fn new(g: &mut Gpu, mode: Mode, [width, height]: [u32; 2]) -> Result<Self> {
        let encode = matches!(mode, Mode::Encode);
        let api = khr::video_queue::Instance::load(&g.instance._entry, &g.instance.api);
        let profile = vk::VideoProfileInfoKHR::default()
            .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
            .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
            .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8);
        let mut ep = vk::VideoEncodeAV1ProfileInfoKHR::default();
        let mut dp = vk::VideoDecodeAV1ProfileInfoKHR::default();
        let profile = if encode {
            profile
                .video_codec_operation(vk::VideoCodecOperationFlagsKHR::ENCODE_AV1)
                .push(&mut ep)
        } else {
            profile
                .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
                .push(&mut dp)
        };
        if encode {
            let mut feedback = vk::QueryPoolVideoEncodeFeedbackCreateInfoKHR::default()
                .encode_feedback_flags(
                    vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BUFFER_OFFSET
                        | vk::VideoEncodeFeedbackFlagsKHR::BITSTREAM_BYTES_WRITTEN,
                );
            let mut av1 = vk::VideoEncodeAV1ProfileInfoKHR::default();
            let mut query_profile = vk::VideoProfileInfoKHR {
                p_next: std::ptr::null(),
                ..profile
            }
            .push(&mut av1);
            let query = vk::QueryPoolCreateInfo::default()
                .query_type(vk::QueryType::VIDEO_ENCODE_FEEDBACK_KHR)
                .query_count(1);
            // Only append to a non-empty chain. Never thread feedback through the profile.
            let query = unsafe { query.extend(&mut query_profile) }.push(&mut feedback);
            g.query = unsafe { g.create_query_pool(&query, None)? };
        }
        if matches!(mode, Mode::Probe) {
            let api = &g.instance.api;
            let mut status = vk::QueueFamilyQueryResultStatusPropertiesKHR::default();
            let count = unsafe { api.get_physical_device_queue_family_properties2_len(g.physical) };
            let mut families = vec![vk::QueueFamilyProperties2::default(); count];
            families[g.codec.family as usize] =
                vk::QueueFamilyProperties2::default().push(&mut status);
            unsafe { api.get_physical_device_queue_family_properties2(g.physical, &mut families) };
            if status.query_result_status_support != 0 {
                let query = vk::QueryPoolCreateInfo::default()
                    .query_type(vk::QueryType::RESULT_STATUS_ONLY_KHR)
                    .query_count(1);
                let mut query_profile = profile;
                let query = unsafe { query.extend(&mut query_profile) };
                g.query = unsafe { g.create_query_pool(&query, None)? };
            }
        }
        let mut ec = vk::VideoEncodeCapabilitiesKHR::default();
        let mut ea = vk::VideoEncodeAV1CapabilitiesKHR::default();
        let mut dc = vk::VideoDecodeCapabilitiesKHR::default();
        let mut da = vk::VideoDecodeAV1CapabilitiesKHR::default();
        let mut caps = if encode {
            vk::VideoCapabilitiesKHR::default()
                .push(&mut ec)
                .push(&mut ea)
        } else {
            vk::VideoCapabilitiesKHR::default()
                .push(&mut dc)
                .push(&mut da)
        };
        unsafe {
            api.get_physical_device_video_capabilities(g.physical, &profile, &mut caps)
                .context("AV1 Main 8-bit 4:2:0")?;
        }
        let size = vk::Extent2D { width, height };
        let min = caps.min_coded_extent;
        let max = caps.max_coded_extent;
        ensure!(
            (min.width..=max.width).contains(&width)
                && (min.height..=max.height).contains(&height)
                && width % 2 == 0
                && height % 2 == 0
                && width <= 4096
                && width.div_ceil(64) * height.div_ceil(64) <= 2304,
            "unsupported single-tile AV1 extent {width}x{height}"
        );
        // Each keyframe replaces slot 0. No earlier picture is read.
        let slots = u32::from(!encode);
        ensure!(
            caps.max_dpb_slots >= slots && caps.max_active_reference_pictures >= slots,
            "AV1 decoder needs one reconstruction slot"
        );
        let align = caps.min_bitstream_buffer_size_alignment;
        let create = vk::VideoSessionCreateInfoKHR::default()
            .queue_family_index(g.codec.family)
            .video_profile(&profile)
            .max_dpb_slots(slots)
            .max_active_reference_pictures(slots)
            .max_coded_extent(size)
            .picture_format(NV12)
            .reference_picture_format(NV12)
            .std_header_version(&caps.std_header_version);
        g.session = unsafe {
            g.video
                .create_video_session(&create, None)
                .context("AV1 session")?
        };
        let count = unsafe {
            g.video
                .get_video_session_memory_requirements_len(g.session)?
        };
        let mut requirements = vec![vk::VideoSessionMemoryRequirementsKHR::default(); count];
        unsafe {
            g.video
                .get_video_session_memory_requirements(g.session, &mut requirements)?;
        }
        let mut bindings = Vec::new();
        for r in requirements {
            let mem = g.alloc(
                r.memory_requirements,
                vk::MemoryPropertyFlags::empty(),
                Default::default(),
            )?;
            bindings.push(
                vk::BindVideoSessionMemoryInfoKHR::default()
                    .memory_bind_index(r.memory_bind_index)
                    .memory(mem)
                    .memory_size(r.memory_requirements.size),
            );
        }
        unsafe {
            g.video.bind_video_session_memory(g.session, &bindings)?;
        }
        Self::parameters(g, size, encode)?;

        let mut list =
            vk::VideoProfileListInfoKHR::default().profiles(std::slice::from_ref(&profile));
        let bits = if encode {
            vk::BufferUsageFlags::VIDEO_ENCODE_DST_KHR
        } else {
            vk::BufferUsageFlags::VIDEO_DECODE_SRC_KHR
        };
        let (stream, memory) = g.buffer(
            vk::BufferCreateInfo::default()
                .size(CAPACITY)
                .usage(bits)
                .push(&mut list),
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        let dpb = vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR;
        let shared = !encode
            && dc
                .flags
                .contains(vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_COINCIDE);
        let (mut picture_use, work_use) = if encode {
            (
                vk::ImageUsageFlags::VIDEO_ENCODE_SRC_KHR,
                vk::ImageUsageFlags::TRANSFER_DST,
            )
        } else {
            (
                vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR,
                vk::ImageUsageFlags::SAMPLED,
            )
        };
        if shared {
            picture_use |= dpb;
        }
        // The decoder samples the NV12 planes as R8 and RG8, without an
        // image-to-buffer transfer or a second full-sized NV12 allocation.
        let families = [g.work.family, g.codec.family];
        let base = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(NV12)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .push(&mut list);
        let mut info = base.usage(picture_use | work_use);
        if !encode {
            let mut profiles =
                vk::VideoProfileListInfoKHR::default().profiles(std::slice::from_ref(&profile));
            let query = vk::PhysicalDeviceVideoFormatInfoKHR::default()
                .image_usage(info.usage)
                .push(&mut profiles);
            let count =
                unsafe { api.get_physical_device_video_format_properties_len(g.physical, &query) }
                    .context("query AV1 decode with sampled NV12 output")?;
            let mut formats = vec![vk::VideoFormatPropertiesKHR::default(); count];
            unsafe {
                api.get_physical_device_video_format_properties(g.physical, &query, &mut formats)?
            };
            info = info.flags(vk::ImageCreateFlags::MUTABLE_FORMAT);
            ensure!(
                formats.iter().any(|f| f.format == NV12
                    && f.image_tiling == info.tiling
                    && f.image_type == info.image_type
                    && f.image_create_flags.contains(info.flags)),
                "AV1 decoder does not support sampling NV12 planes (usage {:?})",
                info.usage
            );
        }
        if families[0] != families[1] {
            info = info
                .sharing_mode(vk::SharingMode::CONCURRENT)
                .queue_family_indices(&families);
        }
        let mut allocate_picture = |info, usage| -> Result<_> {
            let image = g.image(&info)?;
            let mem = g.alloc(
                unsafe { g.get_image_memory_requirements(image) },
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
                Default::default(),
            )?;
            unsafe { g.bind_image_memory(image, mem, 0)? };
            let view = g.view(image, NV12, usage, vk::ImageAspectFlags::COLOR)?;
            let picture = vk::VideoPictureResourceInfoKHR::default()
                .coded_extent(size)
                .image_view_binding(view);
            Ok((image, picture))
        };
        let (image, picture) = allocate_picture(info, picture_use)?;
        let separate_dpb = if encode || shared {
            None
        } else {
            Some(allocate_picture(base.usage(dpb), dpb)?)
        };
        let bytes = if encode {
            width.next_multiple_of(4) * height * 3 / 2
        } else {
            width * height * 4
        };
        let buffer = vk::BufferCreateInfo::default().size(bytes.into()).usage(
            vk::BufferUsageFlags::STORAGE_BUFFER
                | vk::BufferUsageFlags::TRANSFER_SRC
                | vk::BufferUsageFlags::TRANSFER_DST,
        );
        let (packed, _) = g.buffer(buffer, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        if !encode {
            let y = g.view(
                image,
                vk::Format::R8_UNORM,
                work_use,
                vk::ImageAspectFlags::PLANE_0,
            )?;
            let uv = g.view(
                image,
                vk::Format::R8G8_UNORM,
                work_use,
                vk::ImageAspectFlags::PLANE_1,
            )?;
            g.conversion(
                packed,
                &[y, uv],
                include_bytes!(concat!(env!("OUT_DIR"), "/decode.spv")),
            )?;
        }
        Ok(Self {
            size,
            picture,
            image,
            separate_dpb,
            stream,
            memory,
            packed,
            align,
            first: true,
        })
    }

    fn parameters(g: &mut Gpu, size: vk::Extent2D, encode: bool) -> Result<()> {
        // Both endpoints use the same restricted AV1 sequence (8-bit limited range BT.709).
        let mut color: StdVideoAV1ColorConfig = unsafe { std::mem::zeroed() };
        color.BitDepth = 8;
        color.subsampling_x = 1;
        color.subsampling_y = 1;
        color.color_primaries = 1;
        color.transfer_characteristics = 1;
        color.matrix_coefficients = 1;
        color.flags.set_color_description_present_flag(1);
        let mut sequence: StdVideoAV1SequenceHeader = unsafe { std::mem::zeroed() };
        sequence.pColorConfig = &color;
        sequence.frame_width_bits_minus_1 = (size.width - 1).ilog2() as u8;
        sequence.frame_height_bits_minus_1 = (size.height - 1).ilog2() as u8;
        sequence.max_frame_width_minus_1 = (size.width - 1) as u16;
        sequence.max_frame_height_minus_1 = (size.height - 1) as u16;
        let mut point: StdVideoEncodeAV1OperatingPointInfo = unsafe { std::mem::zeroed() };
        point.seq_level_idx = 13;
        let mut enc = vk::VideoEncodeAV1SessionParametersCreateInfoKHR::default()
            .std_sequence_header(&sequence)
            .std_operating_points(std::slice::from_ref(&point));
        let mut dec = vk::VideoDecodeAV1SessionParametersCreateInfoKHR::default()
            .std_sequence_header(&sequence);
        let info = vk::VideoSessionParametersCreateInfoKHR::default().video_session(g.session);
        let info = if encode {
            info.push(&mut enc)
        } else {
            info.push(&mut dec)
        };
        g.params = unsafe { g.video.create_video_session_parameters(&info, None)? };
        Ok(())
    }

    pub fn planes(&self) -> [vk::BufferImageCopy; 2] {
        let vk::Extent2D { width, height } = self.size;
        let pitch = width.next_multiple_of(4);
        let plane = |aspect, div, offset| {
            vk::BufferImageCopy::default()
                .buffer_offset(offset)
                .buffer_row_length(pitch / div)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(aspect)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: width / div,
                    height: height / div,
                    depth: 1,
                })
        };
        [
            plane(vk::ImageAspectFlags::PLANE_0, 1, 0),
            plane(vk::ImageAspectFlags::PLANE_1, 2, (pitch * height) as u64),
        ]
    }
}
pub fn transition(
    g: &Gpu,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    old: vk::ImageLayout,
    new: vk::ImageLayout,
    from: u32,
    to: u32,
) {
    let b = vk::ImageMemoryBarrier2::default()
        .image(image)
        .old_layout(old)
        .new_layout(new)
        .subresource_range(COLOR)
        .src_queue_family_index(from)
        .dst_queue_family_index(to)
        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE);
    unsafe {
        g.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&[b]),
        );
    }
}

// AV1 tile geometry in 4-pixel mode-info units and 64-pixel superblocks.
pub struct Tile {
    cols: [u16; 2],
    rows: [u16; 2],
    w: u16,
    h: u16,
}
impl Tile {
    pub fn new(vk::Extent2D { width, height }: vk::Extent2D) -> Self {
        Self {
            cols: [0, 2 * width.div_ceil(8) as u16],
            rows: [0, 2 * height.div_ceil(8) as u16],
            w: (width.div_ceil(64) - 1) as u16,
            h: (height.div_ceil(64) - 1) as u16,
        }
    }
    pub fn info(&self) -> StdVideoAV1TileInfo {
        let mut tile: StdVideoAV1TileInfo = unsafe { std::mem::zeroed() };
        tile.flags.set_uniform_tile_spacing_flag(1);
        tile.TileCols = 1;
        tile.TileRows = 1;
        tile.pMiColStarts = self.cols.as_ptr();
        tile.pMiRowStarts = self.rows.as_ptr();
        tile.pWidthInSbsMinus1 = &self.w;
        tile.pHeightInSbsMinus1 = &self.h;
        tile
    }
}
