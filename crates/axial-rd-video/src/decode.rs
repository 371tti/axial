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
        let dpb = vk::ImageLayout::VIDEO_DECODE_DPB_KHR;
        let (dst, reconstructed) = if let Some((image, picture)) = &v.separate_dpb {
            trace("separate DPB and output");
            transition(
                g,
                cmd,
                *image,
                vk::ImageLayout::UNDEFINED,
                dpb,
                family,
                family,
            );
            (vk::ImageLayout::VIDEO_DECODE_DST_KHR, picture)
        } else {
            trace("shared DPB and output");
            (dpb, &v.picture)
        };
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
        // Bind the resource without a prior association. Decode writes slot 0
        // but does not consume it as a reference for any subsequent frame.
        let resource = vk::VideoReferenceSlotInfoKHR::default()
            .slot_index(-1)
            .picture_resource(reconstructed);
        let mut key: StdVideoDecodeAV1ReferenceInfo = unsafe { std::mem::zeroed() };
        key.frame_type = pic.frame_type as u8;
        let mut dpb_info = vk::VideoDecodeAV1DpbSlotInfoKHR::default().std_reference_info(&key);
        let setup = resource.slot_index(0).push(&mut dpb_info);
        let info = vk::VideoDecodeInfoKHR::default()
            .src_buffer(v.stream)
            .src_buffer_range(range)
            .dst_picture_resource(v.picture)
            .setup_reference_slot(&setup)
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
                    .reference_slots(&[resource])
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
        // The video family can be decode-only. Keep the layout transition
        // with the copy, after the graphics queue waits for decode completion.
        let cmd = g.begin(g.work)?;
        trace("transitioning decoded image for copy");
        transition(
            g,
            cmd,
            v.image,
            dst,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            family,
            family,
        );
        trace("copying NV12 on graphics queue");
        unsafe {
            g.cmd_copy_image_to_buffer(
                cmd,
                v.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                v.packed,
                &v.planes(),
            );
            g.work_barrier(
                vk::AccessFlags2::TRANSFER_WRITE,
                vk::AccessFlags2::SHADER_READ | vk::AccessFlags2::TRANSFER_READ,
            );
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
        let (rgb, _) = gpu.buffer(
            vk::BufferCreateInfo::default()
                .size(u64::from(size[0] * size[1]) * 4)
                .usage(vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_SRC),
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        gpu.conversion(video.packed, crate::gpu::Color::Destination(rgb))?;
        gpu.probe_pipeline = gpu.compute_pipeline(
            include_bytes!(concat!(env!("OUT_DIR"), "/decode.spv")),
            c"summarize",
        )?;
        let (report, memory) = gpu.buffer(
            vk::BufferCreateInfo::default()
                .size(16)
                .usage(vk::BufferUsageFlags::TRANSFER_DST),
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        let mut d = Self { gpu, video };
        let cmd = d.decode(data, |step| eprintln!("probe: {step}"))?;
        eprintln!("probe: converting and submitting GPU work");
        let g = &d.gpu;
        g.convert(d.video.size, d.video.size);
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
            g.cmd_copy_buffer(cmd, rgb, report, &[vk::BufferCopy::default().size(16)]);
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
        let [low, high, rgb_low, rgb_high] = unsafe {
            let ptr = g.map_memory(memory, 0, 16, vk::MemoryMapFlags::empty())?;
            let ranges = ptr
                .cast::<[u32; 4]>()
                .read()
                .map(|x| [x as u8, (x >> 8) as u8, (x >> 16) as u8]);
            g.unmap_memory(memory);
            ranges
        };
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
