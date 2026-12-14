use std::{
    io::{self, Read, Write},
    net::{SocketAddr, UdpSocket},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use super::{Session, line};
use numr::runtime::wgpu::WgpuRuntime;
use vidr::{
    Dimensions, Rational,
    decode::{ChromaLocation, ColorFacts, PixelFormat},
    encode::{EncodeCodec, EncodeConfig, EncodeFrame, Encoder, RateControl},
    frame::{ColorMatrix, HostFrame, rgba8_to_nv12_into, upload_planes},
    vulkan::{VulkanDevice, VulkanEncoder, VulkanOptions},
};

pub struct Video {
    free: mpsc::Receiver<Vec<u8>>,
    submit: mpsc::Sender<Vec<u8>>,
    header: String,
    interval: Duration,
    pub next: Instant,
}

impl Video {
    pub fn start(
        peer: SocketAddr,
        size: [usize; 2],
        generation: u32,
        settings: &str,
    ) -> io::Result<Self> {
        let mut values = settings
            .split_ascii_whitespace()
            .map(|s| s.parse::<u32>().ok());
        let (
            Some(Some(fps @ 1..=120)),
            Some(Some(kbps @ 100..=100_000)),
            Some(Some(gop @ 1..=600)),
            None,
        ) = (values.next(), values.next(), values.next(), values.next())
        else {
            return Err(io::Error::other("expected video FPS KBPS GOP"));
        };
        let [w, h] = size;
        if w % 2 != 0 || h % 2 != 0 {
            return Err(io::Error::other("NV12 requires even viewport dimensions"));
        }
        let udp = UdpSocket::bind(if peer.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })?;
        udp.connect(peer)?;
        udp.set_write_timeout(Some(Duration::from_secs(1)))?;
        let dimensions = Dimensions::new(w as u32, h as u32).map_err(io::Error::other)?;
        let mut config = EncodeConfig::new(
            EncodeCodec::Av1,
            w as u32,
            h as u32,
            PixelFormat::Nv12,
            Rational::new(fps.into(), 1).map_err(io::Error::other)?,
            Rational::new(1, fps.into()).map_err(io::Error::other)?,
        );
        config.rate_control = RateControl::Bitrate {
            average: kbps * 1000,
            maximum: Some(kbps * 1000),
        };
        config.gop_length = gop;
        config.b_frames = 0;
        config.color = ColorFacts {
            matrix_coefficients: 1,
            transfer_characteristics: 1,
            colour_primaries: 1,
            full_range: false,
            chroma_location: Some(ChromaLocation::Left),
        };

        // vidr supplies the AV1 structures missing from ash 0.38 and submits
        // vkCmdEncodeVideoKHR. Only open the Vulkan backend.
        let device = VulkanDevice::open_shared(VulkanOptions { validation: false })
            .map_err(io::Error::other)?;
        let mut encoder = VulkanEncoder::new(&device, config).map_err(io::Error::other)?;
        eprintln!(
            "axial-rd: {} AV1 {w}x{h} {fps} fps {}",
            device.name(),
            encoder.rate_control()
        );
        let (recycle, free) = mpsc::channel();
        let (submit, frames) = mpsc::channel::<Vec<u8>>();
        recycle.send(vec![0; w * h * 4]).unwrap();
        thread::Builder::new()
            .name("rd-av1".into())
            .spawn(move || {
                let mut host = HostFrame::new();
                let mut sequence = 0u32;
                let run = || -> Result<(), Box<dyn std::error::Error>> {
                    for (pts, mut pixels) in frames.into_iter().enumerate() {
                        for pixel in pixels.chunks_exact_mut(4) {
                            pixel.swap(0, 2);
                        }
                        rgba8_to_nv12_into(&pixels, w, h, ColorMatrix::Bt709, &mut host)?;
                        let (y, uv) = upload_planes::<WgpuRuntime>(
                            device.numr_device(),
                            host.planes(),
                            PixelFormat::Nv12,
                        )?;
                        let frame =
                            EncodeFrame::from_packed_planes(&y, &uv, PixelFormat::Nv12, dimensions);
                        encoder.send(&frame, pts as i64, 1)?;
                        while let Some(packet) = encoder.receive() {
                            transmit(&udp, generation, sequence, &packet.data)?;
                            sequence = sequence.wrapping_add(1);
                        }
                        if recycle.send(pixels).is_err() {
                            break;
                        }
                    }
                    Ok(())
                };
                if let Err(e) = run() {
                    eprintln!("axial-rd: AV1 stream failed: {e}");
                }
            })?;
        Ok(Self {
            free,
            submit,
            header: format!("BGRA8 {w} {h} "),
            interval: Duration::from_secs_f64(1. / fps as f64),
            next: Instant::now(),
        })
    }

    pub fn capture(&mut self, seat: &mut Session) -> io::Result<()> {
        self.next = Instant::now() + self.interval;
        let mut pixels = match self.free.try_recv() {
            Ok(pixels) => pixels,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(_) => return Err(io::Error::other("AV1 upload stopped")),
        };
        writeln!(seat.0.get_mut(), "capture")?;
        let reply = line(&mut seat.0)?;
        if !reply.starts_with(&self.header) {
            return Err(io::Error::other(reply));
        }
        seat.0.read_exact(&mut pixels)?;
        self.submit
            .send(pixels)
            .map_err(|_| io::Error::other("AV1 upload stopped"))
    }
}

fn transmit(udp: &UdpSocket, generation: u32, frame: u32, data: &[u8]) -> io::Result<()> {
    let mut packet = [0u8; 1200];
    packet[..4].copy_from_slice(b"ARD1");
    packet[4..8].copy_from_slice(&generation.to_be_bytes());
    packet[8..12].copy_from_slice(&frame.to_be_bytes());
    packet[12..16].copy_from_slice(&(data.len() as u32).to_be_bytes());
    for (index, chunk) in data.chunks(1180).enumerate() {
        packet[16..20].copy_from_slice(&((index * 1180) as u32).to_be_bytes());
        packet[20..20 + chunk.len()].copy_from_slice(chunk);
        udp.send(&packet[..20 + chunk.len()])?;
    }
    Ok(())
}
