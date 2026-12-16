//! Windows AV1 Main hardware decode. Decode, conversion and presentation
//! are ordered on one immediate context, owned by the video worker.
mod params;
mod probe;

use crate::av1::header;
use anyhow::{Context, Result, bail, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    mem::ManuallyDrop,
    ptr,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{GUID, Interface},
};

const PROFILE: GUID = D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0;
const NO_ENCRYPTION: GUID = GUID::from_u128(0x1b81bed0_a0c7_11d3_b984_00c04f2e73c5);
const BGRA: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const SAMPLE: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
    Count: 1,
    Quality: 0,
};

pub struct Decoder {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video: ID3D11VideoContext1,
    decoder: ID3D11VideoDecoder,
    nv12: ID3D11Texture2D,
    targets: [ID3D11VideoDecoderOutputView; 2],
    formats: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    inputs: [ID3D11VideoProcessorInputView; 2],
    size: [u32; 2],
    frame: u32,
}

fn texture(device: &ID3D11Device, desc: D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
    let mut image = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut image))? };
    image.context("D3D11 returned no texture")
}

impl Decoder {
    pub fn check() -> Result<()> {
        Self::new([640, 480], false).map(drop)
    }

    fn new(size: [u32; 2], stats: bool) -> Result<Self> {
        let [width, height] = size;
        crate::av1::validate_extent(size)?;
        unsafe {
            let mut device = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
            .context("create D3D11 video device")?;
            let device = device.context("D3D11 returned no device")?;
            if stats {
                let desc = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()?;
                let name = String::from_utf16_lossy(&desc.Description);
                eprintln!(
                    "video GPU={} D3D11 Video AV1 Main NV12 {width}x{height}",
                    name.trim_end_matches('\0')
                );
            }
            let api: ID3D11VideoDevice = device.cast()?;
            let context = device.GetImmediateContext()?;
            let video: ID3D11VideoContext1 = context.cast()?;
            let desc = D3D11_VIDEO_DECODER_DESC {
                Guid: PROFILE,
                SampleWidth: width,
                SampleHeight: height,
                OutputFormat: DXGI_FORMAT_NV12,
            };
            ensure!(
                api.CheckVideoDecoderFormat(&PROFILE, DXGI_FORMAT_NV12)?
                    .as_bool(),
                "D3D11 AV1 Main hardware decode to NV12 unavailable"
            );
            let mut config = D3D11_VIDEO_DECODER_CONFIG::default();
            let mut decoder = None;
            for i in 0..api.GetVideoDecoderConfigCount(&desc)? {
                api.GetVideoDecoderConfig(&desc, i, &mut config)?;
                if config.ConfigBitstreamRaw == 1
                    && config.guidConfigBitstreamEncryption == NO_ENCRYPTION
                {
                    decoder = Some(
                        api.CreateVideoDecoder(&desc, &config)
                            .context("create AV1 decoder")?,
                    );
                    break;
                }
            }
            let decoder = decoder.context("no unencrypted D3D11 AV1 bitstream configuration")?;
            // Allocate complete superblocks, but present only the coded rectangle.
            let nv12 = texture(
                &device,
                D3D11_TEXTURE2D_DESC {
                    Width: width.next_multiple_of(128),
                    Height: height.next_multiple_of(128),
                    MipLevels: 1,
                    ArraySize: 2,
                    SampleDesc: SAMPLE,
                    Format: DXGI_FORMAT_NV12,
                    BindFlags: D3D11_BIND_DECODER.0 as u32,
                    ..Default::default()
                },
            )
            .context("allocate AV1 NV12 output")?;
            // Slice 0 is the persistent keyframe. Slice 1 contains disposable predictions.
            let target = |slice| -> Result<_> {
                let mut view = None;
                api.CreateVideoDecoderOutputView(
                    &nv12,
                    &D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC {
                        DecodeProfile: PROFILE,
                        ViewDimension: D3D11_VDOV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC_0 {
                            Texture2D: D3D11_TEX2D_VDOV { ArraySlice: slice },
                        },
                    },
                    Some(&mut view),
                )
                .context("create AV1 output view")?;
                view.context("missing decoder output")
            };
            let targets = [target(0)?, target(1)?];
            let rate = DXGI_RATIONAL {
                Numerator: 60,
                Denominator: 1,
            };
            let formats =
                api.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                    InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                    InputWidth: width,
                    InputHeight: height,
                    InputFrameRate: rate,
                    OutputWidth: width,
                    OutputHeight: height,
                    OutputFrameRate: rate,
                    Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
                })?;
            let processor = api
                .CreateVideoProcessor(&formats, 0)
                .context("create NV12 video processor")?;
            let input = |slice| -> Result<_> {
                let mut view = None;
                api.CreateVideoProcessorInputView(
                    &nv12,
                    &formats,
                    &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                        ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                            Texture2D: D3D11_TEX2D_VPIV {
                                ArraySlice: slice,
                                MipSlice: 0,
                            },
                        },
                        ..Default::default()
                    },
                    Some(&mut view),
                )
                .context("create NV12 processor input")?;
                view.context("missing processor input")
            };
            let inputs = [input(0)?, input(1)?];
            let rect = RECT {
                right: width as i32,
                bottom: height as i32,
                ..Default::default()
            };
            video.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&rect));
            video.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            video.VideoProcessorSetStreamColorSpace1(
                &processor,
                0,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            );
            video.VideoProcessorSetOutputColorSpace1(
                &processor,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            );
            Ok(Self {
                device,
                context,
                video,
                decoder,
                nv12,
                targets,
                formats,
                processor,
                inputs,
                size,
                frame: 0,
            })
        }
    }

    fn output(&self, image: &ID3D11Texture2D) -> Result<ID3D11VideoProcessorOutputView> {
        let api: ID3D11VideoDevice = self.device.cast()?;
        let mut view = None;
        unsafe {
            api.CreateVideoProcessorOutputView(
                image,
                &self.formats,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut view),
            )
            .context("create BGRA processor output")?;
        }
        view.context("missing processor output")
    }

    fn upload(
        &self,
        kind: D3D11_VIDEO_DECODER_BUFFER_TYPE,
        bytes: &[u8],
    ) -> Result<D3D11_VIDEO_DECODER_BUFFER_DESC> {
        let len = if kind == D3D11_VIDEO_DECODER_BUFFER_BITSTREAM {
            bytes.len().next_multiple_of(128)
        } else {
            bytes.len()
        };
        let mut capacity = 0;
        let mut dst = ptr::null_mut();
        unsafe {
            self.video
                .GetDecoderBuffer(&self.decoder, kind, &mut capacity, &mut dst)?;
            if len <= capacity as usize {
                ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast(), bytes.len());
                dst.cast::<u8>()
                    .add(bytes.len())
                    .write_bytes(0, len - bytes.len());
            }
            self.video.ReleaseDecoderBuffer(&self.decoder, kind)?;
        }
        ensure!(
            len <= capacity as usize,
            "AV1 decoder buffer {kind:?} needs {len} bytes, got {capacity}"
        );
        Ok(D3D11_VIDEO_DECODER_BUFFER_DESC {
            BufferType: kind,
            DataSize: len as u32,
            ..Default::default()
        })
    }

    fn decode(&mut self, data: &[u8], output: &ID3D11VideoProcessorOutputView) -> Result<bool> {
        let header = header(data)?;
        ensure!(self.frame != 0 || !header.inter, "missing AV1 keyframe");
        let index = usize::from(header.inter);
        let (pic, tile) = params::parameters(self.size, header, data.len().try_into()?);
        unsafe {
            let start = Instant::now();
            loop {
                match self
                    .video
                    .DecoderBeginFrame(&self.decoder, &self.targets[index], 0, None)
                {
                    Ok(()) => break,
                    // E_PENDING or D3DERR_WASSTILLDRAWING: the previous frame is in use.
                    Err(e)
                        if matches!(e.code().0 as u32, 0x8000000a | 0x8876021c)
                            && start.elapsed() < Duration::from_secs(2) =>
                    {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => return Err(e).context("begin D3D11 AV1 frame"),
                }
            }
            let submit = (|| -> Result<()> {
                let buffers = [
                    self.upload(
                        D3D11_VIDEO_DECODER_BUFFER_PICTURE_PARAMETERS,
                        bytemuck::bytes_of(&pic),
                    )?,
                    self.upload(D3D11_VIDEO_DECODER_BUFFER_BITSTREAM, data)?,
                    self.upload(
                        D3D11_VIDEO_DECODER_BUFFER_SLICE_CONTROL,
                        bytemuck::bytes_of(&tile),
                    )?,
                ];
                self.video
                    .SubmitDecoderBuffers(&self.decoder, &buffers)
                    .context("submit D3D11 AV1 frame")
            })();
            let end = self.video.DecoderEndFrame(&self.decoder);
            submit?;
            end.context("end D3D11 AV1 frame")?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                InputFrameOrField: self.frame,
                pInputSurface: ManuallyDrop::new(Some(self.inputs[index].clone())),
                ..Default::default()
            };
            let result = self.video.VideoProcessorBlt(
                &self.processor,
                output,
                self.frame,
                std::slice::from_ref(&stream),
            );
            ManuallyDrop::drop(&mut stream.pInputSurface);
            result.context("convert NV12 to BGRA")?;
        }
        self.frame = self.frame.wrapping_add(1).max(1);
        Ok(index == 0)
    }
}

pub struct Presenter<W> {
    output: ID3D11VideoProcessorOutputView,
    chain: IDXGISwapChain1,
    decoder: Decoder,
    _window: W,
}

impl<W: HasWindowHandle> Presenter<W> {
    pub fn new(window: W, size: [u32; 2], stats: bool) -> Result<Self> {
        let RawWindowHandle::Win32(raw) = window.window_handle()?.as_raw() else {
            bail!("D3D11 presentation requires a Win32 window");
        };
        let hwnd = HWND(raw.hwnd.get() as *mut _);
        let decoder = Decoder::new(size, stats)?;
        // DXGI stretches the fixed source resolution to the current client area.
        let chain = unsafe {
            let adapter = decoder.device.cast::<IDXGIDevice>()?.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let chain = factory
                .CreateSwapChainForHwnd(
                    &decoder.device,
                    hwnd,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: size[0],
                        Height: size[1],
                        Format: BGRA,
                        SampleDesc: SAMPLE,
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: 2,
                        Scaling: DXGI_SCALING_STRETCH,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                        ..Default::default()
                    },
                    None,
                    None,
                )
                .context("create D3D11 swapchain")?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            chain
        };
        let back: ID3D11Texture2D = unsafe { chain.GetBuffer(0)? };
        let output = decoder.output(&back)?;
        Ok(Self {
            output,
            chain,
            decoder,
            _window: window,
        })
    }

    pub fn present(&mut self, frame: &[u8], [width, height]: [u32; 2]) -> Result<bool> {
        if width == 0 || height == 0 {
            return Ok(false);
        }
        let key = self.decoder.decode(frame, &self.output)?;
        unsafe {
            self.chain
                .Present(1, DXGI_PRESENT(0))
                .ok()
                .context("present D3D11 frame")?;
        }
        Ok(key)
    }
}
