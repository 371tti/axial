use smithay::backend::{
    libinput::{LibinputInputBackend, LibinputSessionInterface},
    session::{Session as _, libseat::LibSeatSession},
};
use smithay::reexports::input::Libinput;

mod kms;
mod wayland;

pub use kms::{
    Connector, KmsDevice, KmsOutput, OutputInfo, ScanoutBuffers, ScanoutPath, ScanoutTarget,
    probe_scanout,
};
pub use wayland::{
    BufferUpdate, CapturePass, CaptureSource, ClientInfo, ClientRole, CopyBatch, CursorImage,
    Decorations, DmabufContent, FrameSurfaces, KeyboardConfig, OutputMode, RouteChange,
    SharedDevices, ShmContent, ShmFormat, SurfaceCommit, Toplevel, ToplevelIcon, ToplevelRequest,
    WaylandControl, WlEvent, accepts_layer_input, check_keymap, root_surface, surface_position,
};

pub fn input_backend(session: &LibSeatSession) -> Result<LibinputInputBackend, &'static str> {
    let mut input = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    input
        .udev_assign_seat(&session.seat())
        .map_err(|_| "failed to assign libinput to the active seat")?;
    Ok(LibinputInputBackend::new(input))
}
