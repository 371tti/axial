//! AV1 access units are disposable as a whole. Only one incomplete unit is retained.
use anyhow::{Context, Result, ensure};
use quinn::Connection;
use std::time::{Duration, Instant};

pub(crate) const QUEUE_BYTES: usize = 16 << 20;
const HEADER: usize = 16;
const MAX_FRAME: usize = 15 << 20;

pub struct Sender {
    ceiling: u32,
    pub bitrate: u32,
    empty_space: usize,
    pub queued: usize,
    fragments: Option<(u64, usize)>,
    next_adjust: Instant,
    pub dropped: u64,
}

impl Sender {
    pub fn new(empty_space: usize, ceiling: u32) -> Self {
        Self {
            ceiling,
            bitrate: ceiling,
            // Quinn reserves metadata even when no datagrams are queued.
            empty_space,
            fragments: None,
            queued: 0,
            next_adjust: Instant::now(),
            dropped: 0,
        }
    }

    fn admit(&mut self, space: usize, bytes: usize, now: Instant) -> bool {
        self.queued = self.empty_space - space;
        // QUIC handles individual packet losses. Reduce the encoder target
        // only when unsent frames actually accumulate (50 ms of video).
        let backlog = self.queued > self.bitrate as usize / 8 / 20 || bytes > space;
        if now >= self.next_adjust {
            if backlog {
                self.bitrate = (self.bitrate * 3 / 4).max(self.ceiling.min(500_000));
            } else if self.queued == 0 {
                self.bitrate = (self.bitrate + self.ceiling / 10).min(self.ceiling);
            }
            self.next_adjust = now + Duration::from_millis(250);
        }
        if backlog {
            self.dropped += 1;
        }
        !backlog
    }

    pub async fn transmit(
        &mut self,
        connection: &Connection,
        id: u64,
        frame: &[u8],
    ) -> Result<bool> {
        let mtu = connection
            .max_datagram_size()
            .context("peer does not support video datagrams")?;
        ensure!(
            mtu >= 512 && mtu <= u16::MAX as usize,
            "invalid datagram MTU"
        );
        // Repeating an ID lets the receiver fill only the holes. Never mix
        // fragment layouts if path MTU discovery changed the payload size.
        let chunk = match self.fragments {
            Some((last, chunk)) if last == id => {
                if chunk + HEADER > mtu {
                    return Ok(false);
                }
                chunk
            }
            _ => mtu - HEADER,
        };
        ensure!(
            (1..=MAX_FRAME).contains(&frame.len()),
            "AV1 frame empty or exceeds 15 MiB ({} bytes), lower --size",
            frame.len()
        );
        let metadata = QUEUE_BYTES - self.empty_space;
        let bytes = frame.len() + frame.len().div_ceil(chunk) * (HEADER + metadata);
        if !self.admit(
            connection.datagram_send_buffer_space(),
            bytes,
            Instant::now(),
        ) {
            return Ok(false);
        }
        self.fragments = Some((id, chunk));
        // Pace large frames in ~5 ms batches. Sleeping after a whole keyframe
        // has been queued cannot prevent bursts overflowing a slow link.
        let start = tokio::time::Instant::now();
        let batch = (self.ceiling as usize / 8 / 200 / chunk).max(1);
        for (i, payload) in frame.chunks(chunk).enumerate() {
            if i != 0 && i % batch == 0 {
                let elapsed =
                    Duration::from_secs_f64((i * chunk) as f64 * 8. / self.ceiling as f64);
                tokio::time::sleep_until(start + elapsed).await;
            }
            let mut datagram = Vec::with_capacity(HEADER + payload.len());
            datagram.extend(id.to_be_bytes());
            datagram.extend((frame.len() as u32).to_be_bytes());
            datagram.extend((chunk as u16).to_be_bytes());
            datagram.extend((i as u16).to_be_bytes());
            datagram.extend(payload);
            match connection.send_datagram(datagram.into()) {
                Ok(()) => {}
                // The path MTU may shrink while pacing a frame. Only a new
                // frame ID can safely use the smaller fragment size.
                Err(quinn::SendDatagramError::TooLarge) => {
                    self.dropped += 1;
                    return Ok(false);
                }
                Err(error) => return Err(error.into()),
            }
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
    incomplete: u64,
}

impl Receiver {
    /// Partial frames abandoned for a newer ID. A retry with the same ID can
    /// still complete the frame. Entirely unseen IDs cannot be counted here.
    pub fn take_incomplete(&mut self) -> u64 {
        std::mem::take(&mut self.incomplete)
    }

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
            self.incomplete += u64::from(self.remaining != 0);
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
        assert!(rx.push(&packet).expect("valid frame fragment").is_none());
    }
    assert_eq!(
        rx.push(&part(2, 0)).expect("valid frame fragment"),
        Some((2, vec![2; 1024]))
    );
    assert!(
        rx.push(&part(2, 0))
            .expect("valid frame fragment")
            .is_none()
    );
    assert_eq!(rx.take_incomplete(), 1);
    assert!(
        rx.push(&part(3, 1))
            .expect("valid frame fragment")
            .is_none()
    );
    assert_eq!(rx.take_incomplete(), 0);
    assert_eq!(
        rx.push(&part(3, 0)).expect("valid frame fragment"),
        Some((3, vec![3; 1024]))
    );
    assert_eq!(rx.take_incomplete(), 0);
}

#[test]
fn drained_datagram_queue_recovers_the_session_target() {
    let capacity = QUEUE_BYTES - 32;
    let mut sender = Sender::new(capacity, 500_000_000);
    let mut now = Instant::now();
    for _ in 0..20 {
        assert!(!sender.admit(capacity / 2, 180_000, now));
        now += Duration::from_millis(250);
    }
    assert!(sender.bitrate < 10_000_000);
    for _ in 0..12 {
        assert!(sender.admit(capacity, 180_000, now));
        now += Duration::from_millis(250);
    }
    assert_eq!(sender.bitrate, 500_000_000);
}
