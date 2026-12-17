//! Each video worker owns its decoder and GPU context.
mod av1;
pub use av1::validate_extent;

/// Base Q-index actually written by the encoder, including driver adjustments.
pub fn q_index(frame: &[u8]) -> anyhow::Result<u8> {
    Ok(av1::header(frame)?.q)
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
