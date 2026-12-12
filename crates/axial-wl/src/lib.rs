use std::{error::Error as StdError, os::fd::OwnedFd, path::Path};

mod kms;
mod wayland;

pub use kms::{KmsOutput, OutputCandidate, ScanoutTarget, discover_outputs};

pub use wayland::{
    BufferUpdate, CursorImage, FrameCallbacks, OutputMode, ShmContent, ShmFormat, SurfaceCommit,
    ToplevelRequest, WaylandClientSource, WaylandControl, WaylandDisplaySource, WlEvent,
};

use smithay::backend::session::{
    Session as _,
    libseat::{Error, LibSeatSession, LibSeatSessionNotifier},
};
use smithay::reexports::rustix::fs::OFlags;

pub struct Session {
    handle: LibSeatSession,
    notifier: Option<LibSeatSessionNotifier>,
}

impl Session {
    pub fn new() -> Result<Self, Error> {
        let (handle, notifier) = LibSeatSession::new()?;
        Ok(Self {
            handle,
            notifier: Some(notifier),
        })
    }

    pub fn is_active(&self) -> bool {
        self.handle.is_active()
    }

    pub fn open_device(&mut self, path: &Path) -> Result<OwnedFd, Error> {
        self.handle.open(path, OFlags::RDWR)
    }

    pub fn close_device(&mut self, fd: OwnedFd) -> Result<(), Error> {
        self.handle.close(fd)
    }

    pub fn take_notifier(&mut self) -> Result<LibSeatSessionNotifier, Box<dyn StdError>> {
        self.notifier
            .take()
            .ok_or_else(|| "session notifier was already taken".into())
    }

    pub fn input_backend(
        &self,
    ) -> Result<smithay::backend::libinput::LibinputInputBackend, Box<dyn StdError>> {
        use smithay::backend::session::Session as _;
        let mut input = smithay::reexports::input::Libinput::new_with_udev(
            smithay::backend::libinput::LibinputSessionInterface::from(self.handle.clone()),
        );
        input
            .udev_assign_seat(&self.handle.seat())
            .map_err(|_| "failed to assign libinput to the active seat")?;
        Ok(smithay::backend::libinput::LibinputInputBackend::new(input))
    }
}
