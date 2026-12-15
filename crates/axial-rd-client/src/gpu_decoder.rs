//! Windows Vulkan Video AV1 decoder and the small host readback needed by SDL.

use std::{io, sync::Arc};

use numr::runtime::wgpu::get_buffer;
use vidr::{
    decode::{DecodeCodec, Decoder},
    vulkan::{VulkanDecoder, VulkanDevice, VulkanOptions},
};

pub struct Picture {
    width: usize,
    height: usize,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

impl Picture {
    pub fn y_plane(&self) -> &[u8] {
        &self.y
    }
    pub fn y_stride(&self) -> usize {
        self.width
    }
    pub fn u_plane(&self) -> &[u8] {
        &self.u
    }
    pub fn u_stride(&self) -> usize {
        self.width.div_ceil(2)
    }
    pub fn v_plane(&self) -> &[u8] {
        &self.v
    }
    pub fn v_stride(&self) -> usize {
        self.width.div_ceil(2)
    }
}

fn readback(
    device: &VulkanDevice,
    tensor: &numr::tensor::Tensor<numr::runtime::wgpu::WgpuRuntime>,
) -> io::Result<Vec<u8>> {
    let len = tensor.numel() * 4;
    let source = get_buffer(tensor.storage().ptr())
        .ok_or_else(|| io::Error::other("Vulkan decoder plane buffer is missing"))?;
    let gpu = device.client().wgpu_device();
    let staging = gpu.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AV1 decoded plane readback"),
        size: len as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("AV1 decoded plane readback"),
    });
    encoder.copy_buffer_to_buffer(&source, 0, &staging, 0, len as u64);
    device.client().wgpu_queue().submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    staging.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    gpu.poll(wgpu::PollType::wait_indefinitely())
        .map_err(io::Error::other)?;
    receiver
        .recv()
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?;
    let result = staging.get_mapped_range(..).to_vec();
    staging.unmap();
    Ok(result)
}

pub struct DecoderState {
    device: Arc<VulkanDevice>,
    decoder: VulkanDecoder,
    size: [usize; 2],
}

impl DecoderState {
    pub fn new(size: [u32; 2]) -> io::Result<Self> {
        let device = VulkanDevice::open_shared(VulkanOptions { validation: false })
            .map_err(io::Error::other)?;
        let decoder =
            VulkanDecoder::new(&device, DecodeCodec::Av1, &[]).map_err(io::Error::other)?;
        Ok(Self {
            device,
            decoder,
            size: size.map(|v| v as usize),
        })
    }

    pub fn reset(&mut self) -> io::Result<()> {
        self.decoder =
            VulkanDecoder::new(&self.device, DecodeCodec::Av1, &[]).map_err(io::Error::other)?;
        Ok(())
    }

    pub fn decode(&mut self, bytes: &[u8]) -> io::Result<Option<Picture>> {
        self.decoder.send(bytes, 0).map_err(io::Error::other)?;
        let Some(frame) = self.decoder.receive() else {
            return Ok(None);
        };
        if frame.format() != vidr::decode::PixelFormat::Nv12 {
            return Err(io::Error::other(
                "Vulkan AV1 decoder returned non-NV12 frame",
            ));
        }
        let [width, height] = self.size;
        if frame.display().width() as usize != width || frame.display().height() as usize != height
        {
            return Err(io::Error::other(
                "Vulkan AV1 decoder returned unexpected frame dimensions",
            ));
        }
        let y_bytes = readback(&self.device, frame.y())?;
        let uv_bytes = readback(&self.device, frame.uv())?;
        let cw = width.div_ceil(2);
        let ch = height.div_ceil(2);
        let mut y = vec![0; width * height];
        let y_pitch = width.div_ceil(4) * 4;
        for row in 0..height {
            y[row * width..(row + 1) * width]
                .copy_from_slice(&y_bytes[row * y_pitch..row * y_pitch + width]);
        }
        let mut u = vec![0; cw * ch];
        let mut v = vec![0; cw * ch];
        for row in 0..ch {
            for col in 0..cw {
                let source = row * width.div_ceil(4) * 4 + col * 2;
                let target = row * cw + col;
                u[target] = uv_bytes[source];
                v[target] = uv_bytes[source + 1];
            }
        }
        Ok(Some(Picture {
            width,
            height,
            y,
            u,
            v,
        }))
    }
}
