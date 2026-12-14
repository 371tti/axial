use std::{
    io::{self, Read, Write},
    net::{SocketAddr, UdpSocket},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use super::{Session, line};

pub struct Video {
    child: Child,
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
        let child = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-init_hw_device",
                "vulkan=vk",
                "-filter_hw_device",
                "vk",
                "-f",
                "rawvideo",
                "-pixel_format",
                "bgra",
                "-video_size",
                &format!("{w}x{h}"),
                "-framerate",
                &fps.to_string(),
                "-i",
                "pipe:0",
                "-vf",
                "format=nv12,hwupload",
                "-c:v",
                "av1_vulkan",
                "-tune",
                "ll",
                "-async_depth",
                "1",
                "-bf",
                "0",
                "-g",
                &gop.to_string(),
                "-rc_mode",
                "cbr",
                "-b:v",
                &format!("{kbps}k"),
                "-flush_packets",
                "1",
                "-f",
                "ivf",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        // One circulating buffer bounds latency even if the encoder stalls.
        let (recycle, free) = mpsc::channel();
        let (submit, frames) = mpsc::channel::<Vec<u8>>();
        let mut video = Self {
            child,
            free,
            submit,
            header: format!("BGRA8 {w} {h} "),
            interval: Duration::from_secs_f64(1. / fps as f64),
            next: Instant::now(),
        };
        let mut input = video.child.stdin.take().unwrap();
        thread::Builder::new()
            .name("rd-upload".into())
            .spawn(move || {
                if recycle.send(vec![0; w * h * 4]).is_err() {
                    return;
                }
                for pixels in frames {
                    if input.write_all(&pixels).is_err() || recycle.send(pixels).is_err() {
                        break;
                    }
                }
            })?;
        let output = video.child.stdout.take().unwrap();
        thread::Builder::new()
            .name("rd-av1".into())
            .spawn(move || {
                if let Err(e) = transmit(output, udp, generation) {
                    eprintln!("axial-rd: UDP stream failed: {e}");
                }
            })?;
        Ok(video)
    }

    pub fn capture(&mut self, seat: &mut Session) -> io::Result<()> {
        if let Some(status) = self.child.try_wait()? {
            return Err(io::Error::other(format!("av1_vulkan exited: {status}")));
        }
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

impl Drop for Video {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// IVF delimits AV1 access units. Keep UDP payloads below the IPv6 minimum MTU.
fn transmit(mut output: impl Read, udp: UdpSocket, generation: u32) -> io::Result<()> {
    let mut header = [0; 32];
    output.read_exact(&mut header)?;
    if &header[..4] != b"DKIF" || &header[8..12] != b"AV01" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut packet = [0u8; 1200];
    packet[..4].copy_from_slice(b"ARD1");
    packet[4..8].copy_from_slice(&generation.to_be_bytes());
    for frame in 0u32.. {
        let mut prefix = [0; 12];
        if output.read(&mut prefix[..1])? == 0 {
            break;
        }
        output.read_exact(&mut prefix[1..])?;
        let len = u32::from_le_bytes(prefix[..4].try_into().unwrap());
        packet[8..12].copy_from_slice(&frame.to_be_bytes());
        packet[12..16].copy_from_slice(&len.to_be_bytes());
        for offset in (0..len).step_by(1180) {
            packet[16..20].copy_from_slice(&offset.to_be_bytes());
            let end = 20 + (len - offset).min(1180) as usize;
            output.read_exact(&mut packet[20..end])?;
            udp.send(&packet[..end])?;
        }
    }
    Ok(())
}
