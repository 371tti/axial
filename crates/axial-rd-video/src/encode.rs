use crate::{
    codec::{CAPACITY, Codec, Mode, transition},
    gpu::Gpu,
};
use anyhow::{Result, ensure};
use ash::{
    khr,
    vk::{self, TaggedStructure, native::*},
};

pub struct Encoder {
    api: khr::video_encode_queue::Device,
    gpu: Gpu,
    video: Codec,
    q: u32,
    source: vk::Image,
}
impl Encoder {
    #[cfg(target_os = "linux")]
    pub fn new(
        size: [u32; 2],
        node: (i64, i64),
        fd: std::os::fd::OwnedFd,
        stride: u32,
        offset: u32,
        modifier: u64,
    ) -> Result<Self> {
        use std::os::fd::{AsRawFd, IntoRawFd};
        let mut g = Gpu::new(true, None, Some(node))?;
        let video = Codec::new(&mut g, Mode::Encode, size)?;
        let dma = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;
        let planes = [vk::SubresourceLayout::default()
            .row_pitch(stride.into())
            .offset(offset.into())];
        let mut layout = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
            .drm_format_modifier(modifier)
            .plane_layouts(&planes);
        let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(dma);
        let format = vk::Format::B8G8R8A8_UNORM;
        let usage = vk::ImageUsageFlags::SAMPLED;
        let source = g.image(
            &vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .extent(vk::Extent3D {
                    width: size[0],
                    height: size[1],
                    depth: 1,
                })
                .format(format)
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .usage(usage)
                .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                .push(&mut layout)
                .push(&mut external),
        )?;
        let mut req = unsafe { g.get_image_memory_requirements(source) };
        let mut props = vk::MemoryFdPropertiesKHR::default();
        let api = khr::external_memory_fd::Device::load(&g.instance.api, &g);
        unsafe {
            api.get_memory_fd_properties(dma, fd.as_raw_fd(), &mut props)?;
        }
        req.memory_type_bits &= props.memory_type_bits;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(source);
        let mut import = vk::ImportMemoryFdInfoKHR::default()
            .handle_type(dma)
            .fd(fd.as_raw_fd());
        let mem = g.alloc(
            req,
            vk::MemoryPropertyFlags::empty(),
            vk::MemoryAllocateInfo::default()
                .push(&mut dedicated)
                .push(&mut import),
        )?;
        let _ = fd.into_raw_fd();
        unsafe {
            g.bind_image_memory(source, mem, 0)?;
        }
        let view = g.view(source, format, usage, vk::ImageAspectFlags::COLOR)?;
        g.conversion(
            video.packed,
            &[view],
            include_bytes!(concat!(env!("OUT_DIR"), "/encode.spv")),
        )?;
        Ok(Self::with_source(g, video, source))
    }

    fn with_source(gpu: Gpu, video: Codec, source: vk::Image) -> Self {
        let api = khr::video_encode_queue::Device::load(&gpu.instance.api, &gpu);
        Self {
            api,
            gpu,
            video,
            source,
            q: 1,
        }
    }

    pub fn frame(
        &mut self,
        key: bool,
        bitrate: u32,
        fps: u32,
        max_q_index: u32,
    ) -> Result<Vec<u8>> {
        let g = &self.gpu;
        let cmd = g.begin(g.work)?;
        let sampled = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let external = vk::QUEUE_FAMILY_FOREIGN_EXT;
        let size = self.video.size;
        transition(
            g,
            cmd,
            self.source,
            vk::ImageLayout::GENERAL,
            sampled,
            external,
            g.work.family,
        );
        g.convert(
            size,
            vk::Extent2D {
                width: size.width.div_ceil(4),
                height: size.height / 2,
            },
        );
        transition(
            g,
            cmd,
            self.source,
            sampled,
            vk::ImageLayout::GENERAL,
            g.work.family,
            external,
        );
        self.encode_to_budget(key, bitrate, fps, max_q_index)
    }

    fn encode_to_budget(
        &mut self,
        key: bool,
        bitrate: u32,
        fps: u32,
        max_q_index: u32,
    ) -> Result<Vec<u8>> {
        let size = self.video.size;
        let limit = max_q_index.min(self.video.max_q_index);
        // Start references from the available bits per pixel. A cursor-only
        // run can drive prediction Q down to 1 before a costly scene change.
        let seed = reference_q(size.width * size.height, bitrate).min(limit);
        if key {
            self.q = seed.max(self.q.saturating_sub(16));
        }
        self.q = self.q.min(limit);
        let [mut offset, mut len] = self.encode(key)?;
        // Allow a reference up to 1/6 second of the video budget. Keep
        // predictions responsive to changes in scene complexity and bitrate.
        let rate = if key { fps.min(6) } else { fps };
        let budget = bitrate as f32 / (8. * rate as f32);
        // On a scene cut, spend one extra GPU pass instead of stalling the
        // link for several frames. Reuse the converted NV12 buffer.
        if len as f32 > 3. * budget && self.q < limit {
            self.q = (self.q + 48).min(limit);
            self.gpu.begin(self.gpu.work)?;
            [offset, len] = self.encode(key)?;
        }
        let ratio = len as f32 / budget;
        self.q = (self.q as f32 + (ratio.log2() * 16.).clamp(-6., 36.))
            .round()
            .clamp((seed / 2).max(1) as f32, limit as f32) as u32;
        let g = &self.gpu;
        unsafe {
            let ptr = g.map_memory(self.video.memory, 0, CAPACITY, vk::MemoryMapFlags::empty())?;
            let data =
                std::slice::from_raw_parts(ptr.cast::<u8>().add(offset as usize), len as usize)
                    .to_vec();
            g.unmap_memory(self.video.memory);
            Ok(data)
        }
    }
    pub fn check() -> Result<()> {
        let mut g = Gpu::new(true, None, None)?;
        Codec::new(&mut g, Mode::Encode, [640, 480])?;
        Ok(())
    }
    fn encode(&mut self, key: bool) -> Result<[u32; 2]> {
        let g = &self.gpu;
        let v = &mut self.video;
        let cmd = g.work.cmd;
        g.work_barrier(
            vk::AccessFlags2::SHADER_WRITE | vk::AccessFlags2::TRANSFER_WRITE,
            vk::AccessFlags2::TRANSFER_READ,
        );
        let family = vk::QUEUE_FAMILY_IGNORED;
        let dst = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        transition(
            g,
            cmd,
            v.image,
            vk::ImageLayout::UNDEFINED,
            dst,
            family,
            family,
        );
        unsafe {
            g.cmd_copy_buffer_to_image(cmd, v.packed, v.image, dst, &v.planes());
        }
        transition(
            g,
            cmd,
            v.image,
            dst,
            vk::ImageLayout::VIDEO_ENCODE_SRC_KHR,
            family,
            family,
        );
        let cmd = g.begin(g.codec)?;
        unsafe {
            g.cmd_reset_query_pool(cmd, g.query, 0, 1);
        }
        let target = usize::from(!key);
        let layout = vk::ImageLayout::VIDEO_ENCODE_DPB_KHR;
        transition(
            g,
            cmd,
            v.dpb_images[target],
            vk::ImageLayout::UNDEFINED,
            layout,
            family,
            family,
        );
        if !key {
            transition(g, cmd, v.dpb_images[0], layout, layout, family, family);
        }
        let mut reconstructed: StdVideoEncodeAV1ReferenceInfo = unsafe { std::mem::zeroed() };
        reconstructed.frame_type = target as u32;
        let anchor: StdVideoEncodeAV1ReferenceInfo = unsafe { std::mem::zeroed() };
        let mut out =
            vk::VideoEncodeAV1DpbSlotInfoKHR::default().std_reference_info(&reconstructed);
        let mut prev = vk::VideoEncodeAV1DpbSlotInfoKHR::default().std_reference_info(&anchor);
        let mut resources = v.resources(target);
        let setup = resources[0].slot_index(target as i32).push(&mut out);
        resources[1] = resources[1].push(&mut prev);
        let rate = || {
            vk::VideoEncodeRateControlInfoKHR::default()
                .rate_control_mode(vk::VideoEncodeRateControlModeFlagsKHR::DISABLED)
        };
        let mut current = rate();
        let mut begin = vk::VideoBeginCodingInfoKHR::default()
            .video_session(g.session)
            .video_session_parameters(g.params)
            .reference_slots(&resources[..=target]);
        if !v.first {
            begin = begin.push(&mut current);
        }
        unsafe {
            g.video.cmd_begin_video_coding(cmd, &begin);
            if v.first {
                let mut initial = rate();
                let mut quality =
                    vk::VideoEncodeQualityLevelInfoKHR::default().quality_level(v.quality_level);
                let flags = vk::VideoCodingControlFlagsKHR::RESET
                    | vk::VideoCodingControlFlagsKHR::ENCODE_QUALITY_LEVEL
                    | vk::VideoCodingControlFlagsKHR::ENCODE_RATE_CONTROL;
                g.video.cmd_control_video_coding(
                    cmd,
                    &vk::VideoCodingControlInfoKHR::default()
                        .flags(flags)
                        .push(&mut initial)
                        .push(&mut quality),
                );
            }
        }
        let vk::Extent2D { width, height } = v.size;
        let geometry = crate::codec::Tile::new(v.size);
        let tile = geometry.info();
        let mut quant: StdVideoAV1Quantization = unsafe { std::mem::zeroed() };
        quant.base_q_idx = self.q as u8;
        let filter: StdVideoAV1LoopFilter = unsafe { std::mem::zeroed() };
        let mut pic: StdVideoEncodeAV1PictureInfo = unsafe { std::mem::zeroed() };
        pic.flags.set_show_frame(1);
        pic.flags.set_allow_screen_content_tools(1);
        pic.flags.set_force_integer_mv(1);
        pic.flags.set_allow_intrabc(u32::from(key));
        pic.flags.set_error_resilient_mode(1);
        pic.primary_ref_frame = 7;
        pic.frame_type = reconstructed.frame_type;
        pic.refresh_frame_flags = if key { 255 } else { 0 };
        let mut names = [-1; 7];
        if !key {
            names[0] = 0;
        }
        pic.render_width_minus_1 = (width - 1) as u16;
        pic.render_height_minus_1 = (height - 1) as u16;
        pic.TxMode = StdVideoAV1TxMode_STD_VIDEO_AV1_TX_MODE_SELECT;
        pic.pTileInfo = &tile;
        pic.pQuantization = &quant;
        pic.pLoopFilter = &filter;
        let mut av1 = vk::VideoEncodeAV1PictureInfoKHR::default()
            .reference_name_slot_indices(names)
            .prediction_mode(if key {
                vk::VideoEncodeAV1PredictionModeKHR::INTRA_ONLY
            } else {
                vk::VideoEncodeAV1PredictionModeKHR::SINGLE_REFERENCE
            })
            .rate_control_group(if key {
                vk::VideoEncodeAV1RateControlGroupKHR::INTRA
            } else {
                vk::VideoEncodeAV1RateControlGroupKHR::PREDICTIVE
            })
            .std_picture_info(&pic)
            .constant_q_index(self.q);
        let info = vk::VideoEncodeInfoKHR::default()
            .dst_buffer(v.stream)
            .dst_buffer_range(CAPACITY)
            .src_picture_resource(v.picture)
            .setup_reference_slot(&setup)
            .reference_slots(&resources[1..=target])
            .push(&mut av1);
        unsafe {
            g.cmd_begin_query(cmd, g.query, 0, vk::QueryControlFlags::empty());
            self.api.cmd_encode_video(cmd, &info);
            g.cmd_end_query(cmd, g.query, 0);
            g.video.cmd_end_video_coding(cmd, &Default::default());
        }
        g.execute(g.work, g.codec, None, None)?;
        v.first = false;
        let mut result = [[0u32; 2]];
        unsafe {
            g.get_query_pool_results(g.query, 0, &mut result, vk::QueryResultFlags::WAIT)?;
        }
        let [[offset, len]] = result;
        ensure!(
            len > 0 && offset as u64 + len as u64 <= CAPACITY,
            "invalid AV1 encode feedback ({offset}, {len})"
        );
        Ok([offset, len])
    }
}

// Initial estimate for desktop content at 30 fps. Each doubling of the
// pixel load adds 24 Q-index steps. Actual encoded sizes drive subsequent Q.
fn reference_q(pixels: u32, bitrate: u32) -> u32 {
    let pixels_per_bit = pixels as f32 * 30. / bitrate as f32;
    (40. + 24. * pixels_per_bit.log2()).round().max(1.) as u32
}

#[test]
#[ignore]
fn hardware_predictions_survive_a_dropped_frame_and_key_replacement() -> Result<()> {
    let mut gpu = Gpu::new(true, None, None)?;
    let video = Codec::new(&mut gpu, Mode::Encode, [640, 480])?;
    let mut enc = Encoder::with_source(gpu, video, vk::Image::null());
    let mut gpu = Gpu::new(false, None, None)?;
    let video = Codec::new(&mut gpu, Mode::Decode, [640, 480])?;
    let mut dec = crate::Decoder::new(gpu, video);
    let (readback, memory) = dec.gpu.buffer(
        vk::BufferCreateInfo::default()
            .size(640 * 480 * 4)
            .usage(vk::BufferUsageFlags::TRANSFER_DST),
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    )?;
    for (i, gray) in [64u8, 104, 172, 64, 172, 172].into_iter().enumerate() {
        let g = &enc.gpu;
        let cmd = g.begin(g.work)?;
        let key = i == 0 || i == 4;
        // A small edit over a detailed static image catches stale prediction data
        // that a whole-frame change can hide by selecting intra blocks.
        let luma: Vec<u8> = (0..640 * 480)
            .map(|n| {
                let (x, y) = (n % 640, n / 640);
                if x < 64 && y < 64 {
                    gray
                } else if (x / 4 + y / 4 * 31) % 7 < 2 && y % 16 < 12 && x % 64 < 56 {
                    212
                } else {
                    36
                }
            })
            .collect();
        unsafe {
            for (i, chunk) in luma.chunks(65536).enumerate() {
                g.cmd_update_buffer(cmd, enc.video.packed, i as u64 * 65536, chunk);
            }
            g.cmd_fill_buffer(cmd, enc.video.packed, 640 * 480, vk::WHOLE_SIZE, 0x80808080);
        }
        // Change the link budget between references. The first forces
        // compression, the replacement explicitly requests maximum detail.
        let limit = if i < 4 { 200 } else { 1 };
        let data = enc.encode_to_budget(key, 350_000, 30, limit)?;
        let q = crate::av1::header(&data)?.q;
        ensure!(
            if limit == 1 {
                q == 1
            } else {
                q > 1 && q <= 200
            },
            "unexpected Q-index {q} with limit {limit}"
        );
        if i == 1 {
            continue;
        }
        let (cmd, decoded_key) = dec.decode(&data)?;
        ensure!(decoded_key == key, "unexpected coded frame type");
        let g = &dec.gpu;

        g.work_barrier(
            vk::AccessFlags2::SHADER_WRITE,
            vk::AccessFlags2::TRANSFER_READ,
        );
        unsafe {
            g.cmd_copy_buffer(
                cmd,
                dec.video.packed,
                readback,
                &[vk::BufferCopy::default().size(640 * 480 * 4)],
            );
        }
        g.execute(g.codec, g.work, None, None)?;
        unsafe {
            let ptr = g.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?;
            let samples = std::slice::from_raw_parts(ptr.cast::<u8>(), 640 * 480 * 4);
            let expected = ((gray as u32 - 16) * 255 / 219) as u8;
            let max = samples
                .as_chunks::<{ 640 * 4 }>()
                .0
                .iter()
                .take(60)
                .flat_map(|row| &row.as_chunks::<4>().0[..60])
                .flat_map(|p| &p[..3])
                .map(|v| v.abs_diff(expected))
                .max()
                .expect("decoded test region contains RGB samples");
            g.unmap_memory(memory);
            ensure!(max < 5, "decoded frame differs by {max}");
        }
    }
    Ok(())
}
