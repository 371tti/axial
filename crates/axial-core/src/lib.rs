//! Logical scene and window operations. No platform objects or I/O.
#![forbid(unsafe_code)]

pub mod damage;
mod scene;
mod wm;

pub use scene::*;
pub use wm::*;
