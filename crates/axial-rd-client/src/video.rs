use dav1d::{Decoder, Picture, PixelLayout, Settings};
use std::{
    io,
    net::{IpAddr, UdpSocket},
    sync::{Arc, Mutex},
    thread,
};

const CHUNK: usize = 1180;

struct Frame {
    id: u32,
    bytes: Vec<u8>,
    seen: Vec<bool>,
    missing: usize,
}

impl Frame {
    fn new(id: u32, len: usize) -> Self {
        let missing = len.div_ceil(CHUNK);
        Self {
            id,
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
    server: IpAddr,
    size: [u32; 2],
    latest: Latest,
) -> io::Result<thread::JoinHandle<io::Result<()>>> {
    thread::Builder::new()
        .name("rd-decode".into())
        .spawn(move || {
            let mut settings = Settings::default();
            settings.set_max_frame_delay(1);
            settings.set_frame_size_limit(size[0] * size[1]);
            let mut decoder = Decoder::with_settings(&settings).map_err(io::Error::other)?;
            let mut packet = [0u8; 1201];
            let mut generation = 0;
            let mut current: Option<Frame> = None;
            let mut next = 0;
            loop {
                let (n, from) = socket.recv_from(&mut packet)?;
                if from.ip() != server || !(21..=1200).contains(&n) || &packet[..4] != b"ARD1" {
                    continue;
                }
                let [epoch, id, len, offset] = [4, 8, 12, 16]
                    .map(|i| u32::from_be_bytes(packet[i..i + 4].try_into().unwrap()));
                let (len, offset) = (len as usize, offset as usize);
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
                    decoder.flush();
                }
                if id < next || current.as_ref().is_some_and(|f| f.id > id) {
                    continue;
                }
                if current.as_ref().is_none_or(|f| f.id != id) {
                    current = Some(Frame::new(id, len));
                }
                let frame = current.as_mut().unwrap();
                if frame.bytes.len() != len || !frame.insert(offset, &packet[20..n]) {
                    continue;
                }
                if id != next {
                    decoder.flush();
                }
                next = id.wrapping_add(1);
                let bytes = current.take().unwrap().bytes;
                if let Err(e) = decoder.send_data(bytes, None, None, None) {
                    eprintln!("AV1 frame {id}: {e}");
                    decoder.flush();
                    continue;
                }
                loop {
                    match decoder.get_picture() {
                        Ok(pic) => {
                            if [pic.width(), pic.height()] != size
                                || pic.bit_depth() != 8
                                || pic.pixel_layout() != PixelLayout::I420
                            {
                                return Err(io::Error::other("unexpected AV1 picture format"));
                            }
                            *latest.lock().unwrap() = Some(pic);
                        }
                        Err(dav1d::Error::Again) => break,
                        Err(e) => {
                            eprintln!("AV1: {e}");
                            decoder.flush();
                            break;
                        }
                    }
                }
            }
        })
}
