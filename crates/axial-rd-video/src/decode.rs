use crate::{
    codec::{CAPACITY, Codec, Mode, transition},
    gpu::Gpu,
};
use anyhow::{Context, Result, ensure};
use ash::{
    khr,
    vk::{self, TaggedStructure, native::*},
};

// Our AV1 subset is one frame OBU per access unit, no inter references,
// superres, segmentation or CDEF. The driver can override quantization and
// deblocking levels, so read them from the actual encoded header.
struct Header {
    q: u8,
    levels: [u8; 4],
    sharpness: u8,
    tx: u32,
    reduced: u32,
    offset: u32,
}
fn header(data: &[u8]) -> Result<Header> {
    ensure!(
        data.first() == Some(&0x32),
        "expected AV1 frame OBU with size"
    );
    let mut size = 0;
    let mut start = 1;
    loop {
        ensure!(start <= 4, "invalid OBU size");
        let b = *data.get(start).context("truncated OBU size")?;
        size |= usize::from(b & 127) << (7 * (start - 1));
        start += 1;
        if b & 128 == 0 {
            break;
        }
    }
    ensure!(
        size + start == data.len() && size >= 8,
        "invalid AV1 frame length"
    );
    let mut bits = u64::from_be_bytes(data[start..start + 8].try_into()?);
    let mut n = 0usize;
    let mut read = |len: usize| {
        let x = (bits >> (64 - len)) as u8;
        bits <<= len;
        n += len;
        x
    };
    ensure!(
        read(8) == 0x10 && read(3) == 4,
        "expected single-tile AV1 keyframe"
    );
    let q = read(8);
    ensure!(
        q != 0 && read(6) == 0,
        "unexpected AV1 quantization or segmentation"
    );
    let mut levels = [read(6), read(6), 0, 0];
    if levels[0] != 0 || levels[1] != 0 {
        levels[2] = read(6);
        levels[3] = read(6);
    }
    let sharpness = read(3);
    ensure!(read(1) == 0, "unexpected loop filter deltas");
    let tx = 1 + read(1) as u32;
    let reduced = read(1) as u32;
    let offset = (start + n.div_ceil(8)) as u32;
    Ok(Header {
        q,
        levels,
        sharpness,
        tx,
        reduced,
        offset,
    })
}

pub struct Decoder {
    pub(crate) gpu: Gpu,
    pub(crate) video: Codec,
}
impl Decoder {
    pub fn check() -> Result<()> {
        let mut g = Gpu::new(false, None, None)?;
        Codec::new(&mut g, Mode::Decode, [640, 480])?;
        Ok(())
    }
    pub(crate) fn decode(
        &mut self,
        data: &[u8],
        trace: impl Fn(&str),
    ) -> Result<vk::CommandBuffer> {
        let h = header(data)?;
        let g = &self.gpu;
        let v = &mut self.video;
        let range = (data.len() as u64).next_multiple_of(v.align);
        ensure!(range <= CAPACITY, "AV1 bitstream too large");
        trace("uploading AV1 bitstream");
        unsafe {
            let p = g
                .map_memory(v.memory, 0, range, vk::MemoryMapFlags::empty())?
                .cast::<u8>();
            p.copy_from_nonoverlapping(data.as_ptr(), data.len());
            p.add(data.len())
                .write_bytes(0, range as usize - data.len());
            g.unmap_memory(v.memory);
        }
        trace("beginning decode command buffer");
        let cmd = g.begin(g.codec)?;
        let family = vk::QUEUE_FAMILY_IGNORED;
        let dst = vk::ImageLayout::VIDEO_DECODE_DST_KHR;
        transition(
            g,
            cmd,
            v.image,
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
        let mut pic: StdVideoDecodeAV1PictureInfo = unsafe { std::mem::zeroed() };
        pic.frame_type = StdVideoAV1FrameType_STD_VIDEO_AV1_FRAME_TYPE_KEY;
        pic.flags.set_error_resilient_mode(1);
        pic.flags.set_force_integer_mv(1);
        pic.flags.set_reduced_tx_set(h.reduced);
        pic.primary_ref_frame = 7;
        pic.refresh_frame_flags = 255;
        pic.TxMode = h.tx;
        pic.pQuantization = &quant;
        pic.pTileInfo = &tile;
        pic.pLoopFilter = &filter;
        let motion: StdVideoAV1GlobalMotion = unsafe { std::mem::zeroed() };
        let cdef: StdVideoAV1CDEF = unsafe { std::mem::zeroed() };
        let restoration: StdVideoAV1LoopRestoration = unsafe { std::mem::zeroed() };
        let segmentation: StdVideoAV1Segmentation = unsafe { std::mem::zeroed() };
        pic.pGlobalMotion = &motion;
        pic.pCDEF = &cdef;
        pic.pLoopRestoration = &restoration;
        pic.pSegmentation = &segmentation;
        // Intel's Windows driver can read pFilmGrain even with apply_grain off
        // (IGCIT #1488). Keep the flags off and supply valid storage for the call.
        let grain: StdVideoAV1FilmGrain = unsafe { std::mem::zeroed() };
        pic.pFilmGrain = &grain;
        let sizes = [data.len() as u32 - h.offset];
        let offsets = [h.offset];
        let mut av1 = vk::VideoDecodeAV1PictureInfoKHR::default()
            .std_picture_info(&pic)
            .reference_name_slot_indices([-1; 7])
            .tile_offsets(&offsets)
            .tile_sizes(&sizes);
        let info = vk::VideoDecodeInfoKHR::default()
            .src_buffer(v.stream)
            .src_buffer_range(range)
            .dst_picture_resource(v.picture)
            .push(&mut av1);
        let api = khr::video_decode_queue::Device::load(&g.instance.api, g);
        let query = g.query != vk::QueryPool::null();
        unsafe {
            if query {
                g.cmd_reset_query_pool(cmd, g.query, 0, 1);
            }
            trace("vkCmdBeginVideoCodingKHR");
            g.video.cmd_begin_video_coding(
                cmd,
                &vk::VideoBeginCodingInfoKHR::default()
                    .video_session(g.session)
                    .video_session_parameters(g.params),
            );
            if v.first {
                trace("vkCmdControlVideoCodingKHR");
                g.video.cmd_control_video_coding(
                    cmd,
                    &vk::VideoCodingControlInfoKHR::default()
                        .flags(vk::VideoCodingControlFlagsKHR::RESET),
                );
            }
            if query {
                g.cmd_begin_query(cmd, g.query, 0, vk::QueryControlFlags::empty());
            }
            trace("vkCmdDecodeVideoKHR");
            api.cmd_decode_video(cmd, &info);
            if query {
                g.cmd_end_query(cmd, g.query, 0);
            }
            trace("vkCmdEndVideoCodingKHR");
            g.video.cmd_end_video_coding(cmd, &Default::default());
        }
        let sampled = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let next = if v.sample_copy.is_some() {
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL
        } else {
            sampled
        };
        // Release on decode and acquire on graphics across the handoff semaphore.
        // The next keyframe discards the entire previous image after the fence.
        let handoff = |cmd| transition(g, cmd, v.image, dst, next, g.codec.family, g.work.family);
        if g.codec.family != g.work.family {
            handoff(cmd);
        }
        let cmd = g.begin(g.work)?;
        handoff(cmd);
        if let Some(copy) = v.sample_copy {
            trace("copying NV12 into a sampleable GPU image");
            let target = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
            let barrier = |old, new| transition(g, cmd, copy, old, new, family, family);
            barrier(vk::ImageLayout::UNDEFINED, target);
            let regions = v.planes().map(|plane| {
                vk::ImageCopy::default()
                    .src_subresource(plane.image_subresource)
                    .dst_subresource(plane.image_subresource)
                    .extent(plane.image_extent)
            });
            unsafe { g.cmd_copy_image(cmd, v.image, next, copy, target, &regions) };
            barrier(target, sampled);
        } else {
            trace("sampling decoded NV12 planes directly");
        }
        v.first = false;
        Ok(cmd)
    }
}

impl Decoder {
    pub fn probe(size: [u32; 2], data: &[u8]) -> Result<()> {
        eprintln!(
            "probe: received {} bytes, initializing AV1 decoder",
            data.len()
        );
        let mut gpu = Gpu::new(false, None, None)?;
        let video = Codec::new(&mut gpu, Mode::Probe, size)?;
        gpu.probe_pipeline =
            gpu.compute_pipeline(include_bytes!(concat!(env!("OUT_DIR"), "/summarize.spv")))?;
        type Report = [u32; 7];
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
        let mut d = Self { gpu, video };
        let cmd = d.decode(data, |step| eprintln!("probe: {step}"))?;
        eprintln!("probe: converting and submitting GPU work");
        let g = &d.gpu;
        g.convert(d.video.size, d.video.size);
        if d.video.sample_copy.is_some() {
            // Independent of the NV12 image copy and the shader's plane views.
            let offset = u64::from(size[0]) * u64::from(size[1]) * 4;
            let planes = d
                .video
                .planes()
                .map(|p| p.buffer_offset(p.buffer_offset + offset));
            unsafe {
                g.cmd_copy_image_to_buffer(
                    cmd,
                    d.video.image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    d.video.packed,
                    &planes,
                );
            }
        }
        g.work_barrier(
            vk::AccessFlags2::SHADER_WRITE | vk::AccessFlags2::TRANSFER_WRITE,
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
        let [low, high, rgb_low, rgb_high, raw_low, raw_high, _] =
            report.map(|x| [x as u8, (x >> 8) as u8, (x >> 16) as u8]);
        if d.video.sample_copy.is_some() {
            eprintln!(
                "probe: source NV12={raw_low:?}..{raw_high:?} copy mismatches={}/4096",
                report[6]
            );
        }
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
        ensure!(
            report[6] == 0,
            "NV12 transfer readback differs from sampled image"
        );
        ensure!(high != [0; 3], "all sampled NV12 values are zero");
        Ok(())
    }
}
