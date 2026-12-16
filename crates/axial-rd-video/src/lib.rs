//! A video worker owns its queues and a single in-flight frame.
//! No raw pixels ever cross the GPU/host boundary.
mod codec;
mod encode;
mod gpu;
pub use encode::Encoder;
mod decode;
pub use decode::Decoder;
mod present;
pub use present::Presenter;
