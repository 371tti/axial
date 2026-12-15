#[cfg(windows)]
use crate::gpu_decoder::{DecoderState, Picture};
#[cfg(not(windows))]
use dav1d::{Decoder, Picture, PixelLayout, Settings};
use std::{
    io,
    net::UdpSocket,
    sync::{Arc, Mutex, Weak},
    thread,
};

const CHUNK: usize = 1180;

struct Frame {
    id: u32,
    keyframe: bool,
    bytes: Vec<u8>,
    seen: Vec<bool>,
    missing: usize,
}

impl Frame {
    fn new(id: u32, len: usize, keyframe: bool) -> Self {
        let missing = len.div_ceil(CHUNK);
        Self {
            id,
            keyframe,
            bytes: vec![0; len],
            seen: vec![false; missing],
            missing,
        }
    }

    fn insert(&mut self, offset: usize, bytes: &[u8]) -> bool {
        if std::mem::replace(&mut self.seen[offset / CHUNK], true) {
            return false;
        }
        self.bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
        self.missing -= 1;
        self.missing == 0
    }
}

pub type Latest = Arc<Mutex<Option<Picture>>>;

pub fn receive(
    socket: UdpSocket,
    size: [u32; 2],
    latest: Weak<Mutex<Option<Picture>>>,
) -> io::Result<thread::JoinHandle<io::Result<()>>> {
    socket.set_read_timeout(Some(std::time::Duration::from_millis(500)))?;
    thread::Builder::new()
        .name("rd-decode".into())
        .spawn(move || {
            #[cfg(not(windows))]
            let mut decoder = {
                let limit = size[0] * size[1];
                let mut settings = Settings::default();
                settings.set_max_frame_delay(1);
                settings.set_frame_size_limit(limit);
                Decoder::with_settings(&settings).map_err(io::Error::other)?
            };
            #[cfg(windows)]
            let mut decoder = DecoderState::new(size)?;
            let mut packet = [0u8; 1201];
            let mut generation = 0;
            let mut current: Option<Frame> = None;
            let mut next = 0;
            let mut waiting_for_keyframe = true;
            loop {
                if latest.strong_count() == 0 {
                    return Ok(());
                }
                let n = match socket.recv(&mut packet) {
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                        ) =>
                    {
                        continue;
                    }
                    result => result?,
                };
                if !(21..=1200).contains(&n) || &packet[..4] != b"ARD1" {
                    continue;
                }
                let [epoch, id, len, offset] = [4, 8, 12, 16]
                    .map(|i| u32::from_be_bytes(packet[i..i + 4].try_into().unwrap()));
                let keyframe = offset & (1 << 31) != 0;
                let offset = (offset & !(1 << 31)) as usize;
                let len = len as usize;
                if epoch < generation
                    || epoch == 0
                    || len > 32 * 1024 * 1024
                    || offset >= len
                    || offset % CHUNK != 0
                    || n - 20 != (len - offset).min(CHUNK)
                {
                    continue;
                }
                if epoch != generation {
                    generation = epoch;
                    next = 0;
                    current = None;
                    #[cfg(windows)]
                    decoder.reset()?;
                    #[cfg(not(windows))]
                    decoder.flush();
                    waiting_for_keyframe = true;
                }
                if id < next || current.as_ref().is_some_and(|f| f.id > id) {
                    continue;
                }
                if current.as_ref().is_none_or(|f| f.id != id) {
                    current = Some(Frame::new(id, len, keyframe));
                }
                let frame = current.as_mut().unwrap();
                if frame.bytes.len() != len
                    || frame.keyframe != keyframe
                    || !frame.insert(offset, &packet[20..n])
                {
                    continue;
                }
                if id != next {
                    #[cfg(windows)]
                    decoder.reset()?;
                    #[cfg(not(windows))]
                    decoder.flush();
                    waiting_for_keyframe = true;
                }
                next = id.wrapping_add(1);
                if waiting_for_keyframe && !frame.keyframe {
                    current = None;
                    continue;
                }
                let bytes = current.take().unwrap().bytes;
                waiting_for_keyframe = false;
                #[cfg(windows)]
                let decoded = match decoder.decode(&bytes) {
                    Ok(frame) => frame,
                    Err(e) => {
                        eprintln!("AV1 frame {id}: {e}");
                        #[cfg(windows)]
                        decoder.reset()?;
                        #[cfg(not(windows))]
                        decoder.flush();
                        waiting_for_keyframe = true;
                        continue;
                    }
                };
                #[cfg(not(windows))]
                let result = decoder.send_data(bytes, None, None, None);
                #[cfg(not(windows))]
                if let Err(e) = result {
                    eprintln!("AV1 frame {id}: {e}");
                    #[cfg(windows)]
                    decoder.reset()?;
                    #[cfg(not(windows))]
                    decoder.flush();
                    waiting_for_keyframe = true;
                    continue;
                }
                #[cfg(windows)]
                if let Some(pic) = decoded {
                    let Some(latest) = latest.upgrade() else {
                        return Ok(());
                    };
                    *latest.lock().unwrap() = Some(pic);
                }
                loop {
                    #[cfg(not(windows))]
                    let picture = match decoder.get_picture() {
                        Err(dav1d::Error::Again) => Ok(None),
                        result => result.map(Some),
                    };
                    #[cfg(windows)]
                    let picture: io::Result<Option<Picture>> = Ok(None);
                    match picture {
                        Ok(Some(pic)) => {
                            #[cfg(not(windows))]
                            if [pic.width(), pic.height()] != size.map(|v| v as _)
                                || pic.bit_depth() != 8
                                || pic.pixel_layout() != PixelLayout::I420
                            {
                                return Err(io::Error::other("unexpected AV1 picture format"));
                            }
                            let Some(latest) = latest.upgrade() else {
                                return Ok(());
                            };
                            *latest.lock().unwrap() = Some(pic);
                        }
                        Ok(None) => break,
                        Err(e) => {
                            eprintln!("AV1: {e}");
                            #[cfg(windows)]
                            decoder.reset()?;
                            #[cfg(not(windows))]
                            decoder.flush();
                            waiting_for_keyframe = true;
                            break;
                        }
                    }
                }
            }
        })
}
