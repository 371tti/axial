use crate::{
    av1::header,
    codec::{CAPACITY, Codec, Mode, transition},
    gpu::Gpu,
};
use anyhow::{Result, ensure};
use ash::{
    khr,
    vk::{self, TaggedStructure, native::*},
};

pub struct Decoder {
    api: khr::video_decode_queue::Device,
    pub(crate) gpu: Gpu,
    pub(crate) video: Codec,
}
impl Decoder {
    pub(crate) fn new(gpu: Gpu, video: Codec) -> Self {
        let api = khr::video_decode_queue::Device::load(&gpu.instance.api, &gpu);
        Self { api, gpu, video }
    }

    pub fn check() -> Result<()> {
        let mut g = Gpu::new(false, None, None)?;
        Codec::new(&mut g, Mode::Decode, [640, 480])?;
        Ok(())
    }
    pub(crate) fn decode(&mut self, data: &[u8]) -> Result<(vk::CommandBuffer, bool)> {
        let h = header(data)?;
        let g = &self.gpu;
        let v = &mut self.video;
        let range = (data.len() as u64).next_multiple_of(v.align);
        ensure!(range <= CAPACITY, "AV1 bitstream too large");
        unsafe {
            let p = g
                .map_memory(v.memory, 0, range, vk::MemoryMapFlags::empty())?
                .cast::<u8>();
            p.copy_from_nonoverlapping(data.as_ptr(), data.len());
            p.add(data.len())
                .write_bytes(0, range as usize - data.len());
            g.unmap_memory(v.memory);
        }
        let cmd = g.begin(g.codec)?;
        let family = vk::QUEUE_FAMILY_IGNORED;
        let dst = vk::ImageLayout::VIDEO_DECODE_DPB_KHR;
        let target = usize::from(h.inter);
        ensure!(!v.first || !h.inter, "missing AV1 keyframe");
        let image = v.dpb_images[target];
        transition(
            g,
            cmd,
            image,
            vk::ImageLayout::UNDEFINED,
            dst,
            family,
            family,
        );
        let geometry = crate::codec::Tile::new(v.size);
        let tile = geometry.info();
        let mut quant: StdVideoAV1Quantization = unsafe { std::mem::zeroed() };
        quant.base_q_idx = h.q;
        let mut filter: StdVideoAV1LoopFilter = unsafe { std::mem::zeroed() };
        filter.loop_filter_level = h.levels;
        filter.loop_filter_sharpness = h.sharpness;
        filter.flags.set_loop_filter_delta_enabled(h.filter_deltas);
        filter.loop_filter_ref_deltas = crate::av1::REF_DELTAS;
        let mut pic: StdVideoDecodeAV1PictureInfo = unsafe { std::mem::zeroed() };
        pic.frame_type = target as u32;
        pic.interpolation_filter = h.filter;
        pic.flags.set_is_filter_switchable(u32::from(h.filter == 4));
        pic.flags.set_allow_high_precision_mv(h.high_precision);
        pic.flags.set_is_motion_mode_switchable(h.motion_switch);
        pic.flags.set_reference_select(h.reference_select);
        pic.flags.set_error_resilient_mode(1);
        pic.flags.set_allow_screen_content_tools(h.screen);
        pic.flags.set_force_integer_mv(h.integer_mv);
        pic.flags.set_allow_intrabc(h.intrabc);
        pic.flags.set_reduced_tx_set(h.reduced);
        pic.primary_ref_frame = 7;
        pic.refresh_frame_flags = if h.inter { 0 } else { 255 };
        pic.TxMode = h.tx;
        pic.pQuantization = &quant;
        pic.pTileInfo = &tile;
        pic.pLoopFilter = &filter;
        // AV1 identity motion has a unit diagonal in 16.16 fixed point.
        let motion = StdVideoAV1GlobalMotion {
            GmType: [0; 8],
            gm_params: [[0, 0, 1 << 16, 0, 0, 1 << 16]; 8],
        };
        let cdef: StdVideoAV1CDEF = unsafe { std::mem::zeroed() };
        let restoration: StdVideoAV1LoopRestoration = unsafe { std::mem::zeroed() };
        let segmentation: StdVideoAV1Segmentation = unsafe { std::mem::zeroed() };
        pic.pGlobalMotion = &motion;
        pic.pCDEF = &cdef;
        pic.pLoopRestoration = &restoration;
        pic.pSegmentation = &segmentation;
        let sizes = [data.len() as u32 - h.offset];
        let offsets = [h.offset];
        let mut reconstructed: StdVideoDecodeAV1ReferenceInfo = unsafe { std::mem::zeroed() };
        reconstructed.frame_type = target as u8;
        let anchor: StdVideoDecodeAV1ReferenceInfo = unsafe { std::mem::zeroed() };
        let mut out =
            vk::VideoDecodeAV1DpbSlotInfoKHR::default().std_reference_info(&reconstructed);
        let mut prev = vk::VideoDecodeAV1DpbSlotInfoKHR::default().std_reference_info(&anchor);
        let mut resources = v.resources(target);
        let setup = resources[0].slot_index(target as i32).push(&mut out);
        resources[1] = resources[1].push(&mut prev);
        let mut av1 = vk::VideoDecodeAV1PictureInfoKHR::default()
            .std_picture_info(&pic)
            .reference_name_slot_indices(if h.inter { [0; 7] } else { [-1; 7] })
            .tile_offsets(&offsets)
            .tile_sizes(&sizes);
        let info = vk::VideoDecodeInfoKHR::default()
            .src_buffer(v.stream)
            .src_buffer_range(range)
            .dst_picture_resource(v.dpb[target])
            .setup_reference_slot(&setup)
            .reference_slots(&resources[1..=target])
            .push(&mut av1);
        let query = g.query != vk::QueryPool::null();
        unsafe {
            if query {
                g.cmd_reset_query_pool(cmd, g.query, 0, 1);
            }
            g.video.cmd_begin_video_coding(
                cmd,
                &vk::VideoBeginCodingInfoKHR::default()
                    .video_session(g.session)
                    .video_session_parameters(g.params)
                    .reference_slots(&resources[..=target]),
            );
            if v.first {
                g.video.cmd_control_video_coding(
                    cmd,
                    &vk::VideoCodingControlInfoKHR::default()
                        .flags(vk::VideoCodingControlFlagsKHR::RESET),
                );
            }
            if query {
                g.cmd_begin_query(cmd, g.query, 0, vk::QueryControlFlags::empty());
            }
            self.api.cmd_decode_video(cmd, &info);
            if query {
                g.cmd_end_query(cmd, g.query, 0);
            }
            g.video.cmd_end_video_coding(cmd, &Default::default());
        }
        let sampled = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let next = if v.sample_copy.is_some() {
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL
        } else {
            sampled
        };
        let cmd = g.begin(g.work)?;
        transition(g, cmd, image, dst, next, family, family);
        if let Some(copy) = v.sample_copy {
            let target = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
            let barrier = |old, new| transition(g, cmd, copy, old, new, family, family);
            barrier(vk::ImageLayout::UNDEFINED, target);
            let regions = v.planes().map(|plane| {
                vk::ImageCopy::default()
                    .src_subresource(plane.image_subresource)
                    .dst_subresource(plane.image_subresource)
                    .extent(plane.image_extent)
            });
            unsafe { g.cmd_copy_image(cmd, image, next, copy, target, &regions) };
            barrier(target, sampled);
        } else {
            g.bind_planes(&v.planes[target]);
        }
        g.convert(v.size, v.size);
        if !h.inter && g.probe_pipeline == vk::Pipeline::null() {
            transition(g, cmd, image, next, dst, family, family);
        }
        v.first = false;
        Ok((cmd, !h.inter))
    }

    pub fn probe(size: [u32; 2], data: &[u8]) -> Result<()> {
        let mut gpu = Gpu::new(false, None, None)?;
        let video = Codec::new(&mut gpu, Mode::Probe, size)?;
        gpu.probe_pipeline =
            gpu.compute_pipeline(include_bytes!(concat!(env!("OUT_DIR"), "/summarize.spv")))?;
        type Report = [u32; 4];
        const REPORT_SIZE: u64 = size_of::<Report>() as u64;
        ensure!(
            u64::from(size[0]) * u64::from(size[1]) * 4 >= REPORT_SIZE,
            "frame too small for probe summary"
        );
        let (report, memory) = gpu.buffer(
            vk::BufferCreateInfo::default()
                .size(REPORT_SIZE)
                .usage(vk::BufferUsageFlags::TRANSFER_DST),
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        let mut d = Self::new(gpu, video);
        let (cmd, _) = d.decode(data)?;
        let g = &d.gpu;

        g.work_barrier(
            vk::AccessFlags2::SHADER_WRITE,
            vk::AccessFlags2::SHADER_READ | vk::AccessFlags2::SHADER_WRITE,
        );
        unsafe {
            g.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, g.probe_pipeline);
            g.cmd_dispatch(cmd, 1, 1, 1);
            g.work_barrier(
                vk::AccessFlags2::SHADER_WRITE,
                vk::AccessFlags2::TRANSFER_READ,
            );
            g.cmd_copy_buffer(
                cmd,
                d.video.packed,
                report,
                &[vk::BufferCopy::default().size(REPORT_SIZE)],
            );
        }
        g.execute(g.codec, g.work, None, None)?;
        let status = if g.query != vk::QueryPool::null() {
            let mut result = [vk::QueryResultStatusKHR::NOT_READY];
            unsafe {
                g.get_query_pool_results(
                    g.query,
                    0,
                    &mut result,
                    vk::QueryResultFlags::WITH_STATUS_KHR | vk::QueryResultFlags::WAIT,
                )?;
            }
            Some(result[0])
        } else {
            None
        };
        let report = unsafe {
            let ptr = g.map_memory(memory, 0, REPORT_SIZE, vk::MemoryMapFlags::empty())?;
            let words = ptr.cast::<Report>().read();
            g.unmap_memory(memory);
            words
        };
        let [low, high, rgb_low, rgb_high] =
            report.map(|x| [x as u8, (x >> 8) as u8, (x >> 16) as u8]);
        eprintln!(
            "probe: decode status={} YUV={low:?}..{high:?} RGB={rgb_low:?}..{rgb_high:?}",
            status.map_or_else(|| "unsupported".into(), |s| format!("{s:?}"))
        );
        if let Some(status) = status {
            ensure!(
                status == vk::QueryResultStatusKHR::COMPLETE,
                "AV1 decode status: {status:?}"
            );
        }
        ensure!(high != [0; 3], "all sampled NV12 values are zero");
        Ok(())
    }
}
