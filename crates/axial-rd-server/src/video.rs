use std::{
    io::{self, Write},
    net::{SocketAddr, UdpSocket},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use super::{Session, convert::Converter, line, shared};
use nix::sys::socket::{ControlMessageOwned, MsgFlags, recvmsg};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use vidr::{
    Dimensions, Rational,
    decode::{ChromaLocation, ColorFacts, PixelFormat},
    encode::{EncodeCodec, EncodeConfig, EncodeFrame, Encoder, RateControl},
    vulkan::{VulkanDevice, VulkanEncoder, VulkanOptions},
};

pub struct Video {
    free: mpsc::Receiver<usize>,
    submit: mpsc::Sender<usize>,
    interval: Duration,
    pub next: Instant,
}

impl Video {
    pub fn start(
        seat: &mut Session,
        udp: UdpSocket,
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
        let converter = Converter::new(&device, w, h)?;
        let buffers = [
            gpu_buffer(seat, &device, 0, w * h * 4)?,
            gpu_buffer(seat, &device, 1, w * h * 4)?,
        ];
        let bindings = [
            converter.bind(&device, &buffers[0])?,
            converter.bind(&device, &buffers[1])?,
        ];
        let (recycle, free) = mpsc::channel();
        let (submit, frames) = mpsc::channel::<usize>();
        for slot in 0..2 {
            recycle.send(slot).unwrap();
        }
        thread::Builder::new()
            .name("rd-av1".into())
            .spawn(move || {
                let mut sequence = 0u32;
                let run = || -> Result<(), Box<dyn std::error::Error>> {
                    for (pts, slot) in frames.into_iter().enumerate() {
                        let buffer = &buffers[slot];
                        shared::ownership(&device, buffer, true)?;
                        converter.convert(&device, &bindings[slot]);
                        shared::ownership(&device, buffer, false)?;
                        let frame = EncodeFrame::from_packed_planes(
                            &converter.y,
                            &converter.uv,
                            PixelFormat::Nv12,
                            dimensions,
                        );
                        // vidr waits for the general queue's input copy before returning.
                        encoder.send(&frame, pts as i64, 1)?;
                        while let Some(packet) = encoder.receive() {
                            transmit(
                                &udp,
                                peer,
                                generation,
                                sequence,
                                packet.keyframe,
                                &packet.data,
                            )?;
                            sequence = sequence.wrapping_add(1);
                        }
                        if recycle.send(slot).is_err() {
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
            interval: Duration::from_secs_f64(1. / fps as f64),
            next: Instant::now(),
        })
    }

    pub fn capture(&mut self, seat: &mut Session) -> io::Result<()> {
        self.next = Instant::now() + self.interval;
        let slot = match self.free.try_recv() {
            Ok(slot) => slot,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(_) => return Err(io::Error::other("AV1 upload stopped")),
        };
        seat.command(&format!("gpu-capture {slot}"))?;
        self.submit
            .send(slot)
            .map_err(|_| io::Error::other("AV1 upload stopped"))
    }
}

// The FD arrives once per slot. Subsequent requests only exchange the slot number.
fn gpu_buffer(
    seat: &mut Session,
    device: &VulkanDevice,
    slot: usize,
    len: usize,
) -> io::Result<wgpu::Buffer> {
    writeln!(seat.0.get_mut(), "gpu-buffer {slot}")?;
    let mut tag = [0];
    let mut space = nix::cmsg_space!([i32; 1]);
    let mut bytes = [io::IoSliceMut::new(&mut tag)];
    let msg = recvmsg::<()>(
        seat.0.get_ref().as_raw_fd(),
        &mut bytes,
        Some(&mut space),
        MsgFlags::MSG_CMSG_CLOEXEC,
    )?;
    if msg.bytes == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let mut fds = Vec::new();
    for c in msg.cmsgs()? {
        if let ControlMessageOwned::ScmRights(raw) = c {
            // SCM_RIGHTS installs new descriptors owned by this process.
            fds.extend(
                raw.into_iter()
                    .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) }),
            );
        }
    }
    let reply = line(&mut seat.0)?;
    if tag[0] != b'F' || fds.len() != 1 {
        return Err(io::Error::other(format!(
            "GPU buffer unavailable: {}{reply}",
            tag[0] as char
        )));
    }
    let mut fields = reply.split_ascii_whitespace();
    let (Some(bytes), Some(ty), Some(uuid), None) = (
        fields.next().and_then(|v| v.parse().ok()),
        fields.next().and_then(|v| v.parse().ok()),
        fields.next().and_then(|v| v.parse().ok()),
        fields.next(),
    ) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    shared::import(device, fds.pop().unwrap(), len, bytes, ty, uuid)
}

fn transmit(
    udp: &UdpSocket,
    peer: SocketAddr,
    generation: u32,
    frame: u32,
    keyframe: bool,
    data: &[u8],
) -> io::Result<()> {
    let mut packet = [0u8; 1200];
    packet[..4].copy_from_slice(b"ARD1");
    packet[4..8].copy_from_slice(&generation.to_be_bytes());
    packet[8..12].copy_from_slice(&frame.to_be_bytes());
    packet[12..16].copy_from_slice(&(data.len() as u32).to_be_bytes());
    for (index, chunk) in data.chunks(1180).enumerate() {
        let offset = (index * 1180) as u32;
        packet[16..20]
            .copy_from_slice(&(offset | if keyframe { 1 << 31 } else { 0 }).to_be_bytes());
        packet[20..20 + chunk.len()].copy_from_slice(chunk);
        udp.send_to(&packet[..20 + chunk.len()], peer)?;
    }
    Ok(())
}
