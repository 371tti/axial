//! AV1 access units are disposable as a whole. Only one incomplete unit is retained.
use anyhow::{Context, Result, ensure};
use quinn::Connection;
use std::time::{Duration, Instant};

pub const QUEUE_BYTES: usize = 4 << 20;
const HEADER: usize = 16;
const MAX_FRAME: usize = 3 << 20;

pub struct Sender {
    ceiling: u32,
    pub bitrate: u32,
    congestion: u64,
    next_adjust: Instant,
    pub dropped: u64,
}

impl Sender {
    pub fn new(ceiling: u32) -> Self {
        Self {
            ceiling,
            bitrate: ceiling,
            congestion: 0,
            next_adjust: Instant::now(),
            dropped: 0,
        }
    }

    pub fn transmit(&mut self, connection: &Connection, id: u64, frame: &[u8]) -> Result<bool> {
        let mtu = connection
            .max_datagram_size()
            .context("peer does not support video datagrams")?;
        ensure!(
            mtu >= 512 && mtu <= u16::MAX as usize,
            "invalid datagram MTU"
        );
        let chunk = mtu - HEADER;
        let space = connection.datagram_send_buffer_space();
        let queued = QUEUE_BYTES.saturating_sub(space);
        let path = connection.stats().path;
        let backlog = queued > (self.bitrate as usize / 8 / 10).max(path.cwnd as usize);
        ensure!(
            (1..=MAX_FRAME).contains(&frame.len()),
            "AV1 frame empty or exceeds 3 MiB ({} bytes), increase --max-q-index or lower --size",
            frame.len()
        );
        let fits = frame.len() + frame.len().div_ceil(chunk) * HEADER <= space;
        let now = Instant::now();
        if now >= self.next_adjust {
            if !fits || backlog || path.congestion_events > self.congestion {
                self.bitrate = (self.bitrate * 3 / 4).max(self.ceiling.min(500_000));
            } else if queued == 0 {
                self.bitrate = (self.bitrate + self.ceiling / 20).min(self.ceiling);
            }
            self.congestion = path.congestion_events;
            self.next_adjust = now + Duration::from_millis(250);
        }
        if !fits || backlog {
            self.dropped += 1;
            return Ok(false);
        }
        for (i, payload) in frame.chunks(chunk).enumerate() {
            let mut datagram = Vec::with_capacity(HEADER + payload.len());
            datagram.extend(id.to_be_bytes());
            datagram.extend((frame.len() as u32).to_be_bytes());
            datagram.extend((chunk as u16).to_be_bytes());
            datagram.extend((i as u16).to_be_bytes());
            datagram.extend(payload);
            connection.send_datagram(datagram.into())?;
        }
        Ok(true)
    }
}

#[derive(Default)]
pub struct Receiver {
    id: Option<u64>,
    chunk: usize,
    data: Vec<u8>,
    received: Vec<bool>,
    remaining: usize,
}

impl Receiver {
    pub fn push(&mut self, packet: &[u8]) -> Result<Option<(u64, Vec<u8>)>> {
        ensure!(packet.len() > HEADER, "truncated video datagram");
        let id = u64::from_be_bytes(packet[..8].try_into()?);
        if self
            .id
            .is_some_and(|last| id < last || (id == last && self.remaining == 0))
        {
            return Ok(None);
        }
        let size = u32::from_be_bytes(packet[8..12].try_into()?) as usize;
        let chunk = u16::from_be_bytes(packet[12..14].try_into()?) as usize;
        let index = u16::from_be_bytes(packet[14..16].try_into()?) as usize;
        ensure!(
            (1..=MAX_FRAME).contains(&size) && chunk >= 512 - HEADER,
            "invalid video unit"
        );
        let offset = index * chunk;
        ensure!(
            offset < size && packet.len() - HEADER == chunk.min(size - offset),
            "invalid fragment"
        );
        if self.id != Some(id) {
            self.id = Some(id);
            self.chunk = chunk;
            self.data.resize(size, 0);
            self.remaining = size.div_ceil(chunk);
            self.received.clear();
            self.received.resize(self.remaining, false);
        }
        ensure!(
            self.chunk == chunk && self.data.len() == size,
            "inconsistent video unit"
        );
        if !std::mem::replace(&mut self.received[index], true) {
            self.data[offset..offset + packet.len() - HEADER].copy_from_slice(&packet[HEADER..]);
            self.remaining -= 1;
        }
        Ok((self.remaining == 0).then(|| (id, std::mem::take(&mut self.data))))
    }
}

#[test]
fn missing_duplicates_and_late_fragments_cannot_mix_frames() {
    let part = |id: u64, i: u16| {
        [
            id.to_be_bytes().as_slice(),
            &1024u32.to_be_bytes(),
            &512u16.to_be_bytes(),
            &i.to_be_bytes(),
            &[id as u8; 512],
        ]
        .concat()
    };
    let mut rx = Receiver::default();
    for packet in [part(1, 0), part(2, 1), part(1, 1), part(2, 1)] {
        assert!(rx.push(&packet).unwrap().is_none());
    }
    assert_eq!(rx.push(&part(2, 0)).unwrap(), Some((2, vec![2; 1024])));
    assert!(rx.push(&part(2, 0)).unwrap().is_none());
}
