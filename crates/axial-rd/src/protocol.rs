//! One ordered control stream per connection. Video never uses this stream.
pub mod client;
pub mod video;
use anyhow::{Result, ensure};
use quinn::{RecvStream, SendStream, TransportConfig};
use rustls::pki_types::CertificateDer;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

pub const ALPN: &[u8] = b"axial-rd/7";
pub const PORT: u16 = 4433;
pub const TLS_NAME: &str = "axial.invalid";

pub fn transport() -> Arc<TransportConfig> {
    let mut cfg = TransportConfig::default();
    cfg.max_concurrent_uni_streams(0u32.into())
        .max_concurrent_bidi_streams(1u32.into())
        .keep_alive_interval(Some(Duration::from_secs(5)))
        .datagram_send_buffer_size(video::QUEUE_BYTES)
        .datagram_receive_buffer_size(Some(video::QUEUE_BYTES));
    Arc::new(cfg)
}

pub fn fingerprint(cert: &CertificateDer<'_>) -> Result<String> {
    let key = webpki::EndEntityCert::try_from(cert)?.subject_public_key_info();
    Ok(format!("{:x}", Sha256::digest(key.as_ref())))
}

#[derive(Serialize, Deserialize)]
pub struct Login {
    pub user: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Selection {
    Create { width: u32, height: u32 },
    Share(String),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Open {
    pub target: Selection,
    pub view_only: bool,
    pub bitrate: Option<u32>,
    pub fps: Option<u32>,
    pub max_q_index: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Views(Vec<String>),
    Opened {
        name: String,
        width: u32,
        height: u32,
        bitrate: u32,
        fps: u32,
        max_q_index: u32,
    },
    Pong(u64),
    Error(String),
    TextRejected(String),
    GestureRejected(String),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Control {
    Motion { dx: f64, dy: f64 },
    Button { code: u16, pressed: bool },
    Key { code: u16, pressed: bool },
    Wheel { x: i16, y: i16 },
    Ping(u64),
    Refresh(u64),
    KeyReady(u64),
    Close,
    Text(String),
    // All gesture coordinates are decoded video pixels, origin at the top left.
    BeginViewport { at: [f64; 2] },
    BeginWindow { at: [f64; 2] },
    // Total displacement and magnification since the gesture began.
    Transform { delta: [f64; 2], factor: f64 },
    ResizeWindow { delta: [f64; 2] },
    EndGesture,
    Home,
}

pub async fn send<T: Serialize>(stream: &mut SendStream, value: &T) -> Result<()> {
    let bytes = postcard::to_allocvec(value)
        .map_err(|_| anyhow::anyhow!("cannot encode control message"))?;
    stream
        .write_all(&u16::try_from(bytes.len())?.to_be_bytes())
        .await?;
    stream.write_all(&bytes).await?;
    Ok(())
}

pub async fn receive<T: DeserializeOwned>(stream: &mut RecvStream) -> Result<T> {
    let mut size = [0; 2];
    stream.read_exact(&mut size).await?;
    let mut bytes = vec![0; u16::from_be_bytes(size) as usize];
    stream.read_exact(&mut bytes).await?;
    let (value, extra) = postcard::take_from_bytes(&bytes)
        .map_err(|_| anyhow::anyhow!("malformed control message"))?;
    ensure!(extra.is_empty(), "trailing control data");
    Ok(value)
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
