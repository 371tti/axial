//! Remote desktop transport and video codecs.
pub mod protocol;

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

#[cfg(not(windows))]
mod codec;
#[cfg(not(windows))]
mod decode;
#[cfg(not(windows))]
mod encode;
#[cfg(not(windows))]
mod gpu;
#[cfg(not(windows))]
mod present;
#[cfg(not(windows))]
pub use {decode::Decoder, encode::Encoder, present::Presenter};
