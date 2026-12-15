use std::io;

use numr::{
    dtype::DType,
    runtime::wgpu::{WgpuRuntime, get_buffer},
    tensor::Tensor,
};
use vidr::vulkan::VulkanDevice;

pub struct Converter {
    pub y: Tensor<WgpuRuntime>,
    pub uv: Tensor<WgpuRuntime>,
    pipeline: wgpu::ComputePipeline,
    params: wgpu::Buffer,
    width: u32,
    height: u32,
}

impl Converter {
    pub fn new(device: &VulkanDevice, width: usize, height: usize) -> io::Result<Self> {
        if width % 2 != 0 || height % 2 != 0 || width == 0 || height == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "NV12 dimensions must be positive and even",
            ));
        }
        let pitch = width.div_ceil(4);
        let y = Tensor::empty(&[height, pitch], DType::U32, device.numr_device())
            .map_err(io::Error::other)?;
        let uv = Tensor::empty(&[height / 2, pitch], DType::U32, device.numr_device())
            .map_err(io::Error::other)?;
        let shader =
            device
                .client()
                .wgpu_device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("BGRA8 to limited BT.709 NV12"),
                    source: wgpu::ShaderSource::Wgsl(include_str!("convert.wgsl").into()),
                });
        let pipeline = device.client().wgpu_device().create_compute_pipeline(
            &wgpu::ComputePipelineDescriptor {
                label: Some("BGRA8 to NV12"),
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let params = device
            .client()
            .wgpu_device()
            .create_buffer(&wgpu::BufferDescriptor {
                label: Some("NV12 conversion parameters"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        let mut bytes = [0u8; 16];
        for (chunk, value) in
            bytes
                .chunks_exact_mut(4)
                .zip([width as u32, height as u32, pitch as u32, 0])
        {
            chunk.copy_from_slice(&value.to_ne_bytes());
        }
        device
            .client()
            .wgpu_queue()
            .write_buffer(&params, 0, &bytes);
        Ok(Self {
            y,
            uv,
            pipeline,
            params,
            width: width as u32,
            height: height as u32,
        })
    }

    pub fn bind(&self, device: &VulkanDevice, bgra: &wgpu::Buffer) -> io::Result<wgpu::BindGroup> {
        let y = get_buffer(self.y.storage().ptr())
            .ok_or_else(|| io::Error::other("NV12 Y tensor buffer missing"))?;
        let uv = get_buffer(self.uv.storage().ptr())
            .ok_or_else(|| io::Error::other("NV12 UV tensor buffer missing"))?;
        let bind = device
            .client()
            .wgpu_device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("NV12 conversion buffers"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: bgra.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: y.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uv.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.params.as_entire_binding(),
                    },
                ],
            });
        Ok(bind)
    }

    pub fn convert(&self, device: &VulkanDevice, bind: &wgpu::BindGroup) {
        let mut encoder =
            device
                .client()
                .wgpu_device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("BGRA8 to NV12"),
                });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("BGRA8 to NV12"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.dispatch_workgroups(self.width.div_ceil(32), self.height.div_ceil(8), 1);
        }
        device.client().wgpu_queue().submit([encoder.finish()]);
    }
}

#[test]
#[ignore = "requires a Vulkan Video device"]
fn bt709_packed_rows_with_two_pixel_tail() {
    use wgpu::util::DeviceExt;
    let device =
        VulkanDevice::open_shared(vidr::vulkan::VulkanOptions { validation: false }).unwrap();
    let converter = Converter::new(&device, 6, 2).unwrap();
    // Two pixels each of red, green and blue, repeated on the second row.
    let row = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255]]
        .map(|pixel| pixel.repeat(2))
        .concat();
    let src = device
        .client()
        .wgpu_device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &row.repeat(2),
            usage: wgpu::BufferUsages::STORAGE,
        });
    converter.convert(&device, &converter.bind(&device, &src).unwrap());
    let bytes = |t: &Tensor<WgpuRuntime>| {
        t.to_vec::<u32>()
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let y = bytes(&converter.y);
    for start in [0, 8] {
        assert_eq!(&y[start..start + 6], &[63, 63, 173, 173, 32, 32]);
    }
    assert_eq!(&bytes(&converter.uv)[..6], &[102, 240, 42, 26, 240, 118]);
}
