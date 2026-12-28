//! Remote desktop transport and video codecs.
pub mod protocol;

#[cfg(any(target_os = "android", test))]
pub mod android;
mod av1;
pub use av1::validate_extent;

/// Read the actual Q-index and screen-content permissions after driver overrides.
pub fn frame_stats(frame: &[u8]) -> anyhow::Result<(u8, bool, bool)> {
    let h = av1::header(frame)?;
    Ok((h.q, h.screen != 0, h.intrabc != 0))
}

#[cfg(windows)]
mod d3d11;
#[cfg(windows)]
pub use d3d11::{Decoder, Presenter};

#[cfg(target_os = "linux")]
mod codec;
#[cfg(target_os = "linux")]
mod decode;
#[cfg(target_os = "linux")]
mod encode;
#[cfg(target_os = "linux")]
mod gpu;
#[cfg(target_os = "linux")]
mod present;
#[cfg(target_os = "linux")]
pub use {decode::Decoder, encode::Encoder, present::Presenter};
