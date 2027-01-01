//! Axial owns pending Attach, so validate synchronization at that same boundary.
//! Smithay still owns the transaction, including synchronized children.
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::fs::MetadataExt,
    },
    sync::Arc,
};

use drm::control::{Device, syncobj::Handle};
use rustix::event::{EventfdFlags, epoll, eventfd};
use smithay::{
    reexports::{
        wayland_protocols::wp::linux_drm_syncobj::v1::server::{
            wp_linux_drm_syncobj_manager_v1::{
                self as manager, WpLinuxDrmSyncobjManagerV1 as Manager,
            },
            wp_linux_drm_syncobj_surface_v1::{
                self as sync, WpLinuxDrmSyncobjSurfaceV1 as SyncSurface,
            },
            wp_linux_drm_syncobj_timeline_v1::WpLinuxDrmSyncobjTimelineV1 as TimelineResource,
        },
        wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource},
    },
    wayland::compositor::Barrier,
};

use super::{BufferUpdate, ClientState, ProtocolState, WaylandControl, WlSurface, reject};
use crate::kms::Card;

struct Timeline {
    node: Arc<File>,
    handle: Handle,
}

impl Drop for Timeline {
    fn drop(&mut self) {
        if let Err(e) = Card(self.node.as_fd()).destroy_syncobj(self.handle) {
            eprintln!("axial: destroying DRM timeline: {e}");
        }
    }
}

impl Timeline {
    fn import(node: &Arc<File>, fd: OwnedFd) -> io::Result<Self> {
        let handle = Card(node.as_fd()).fd_to_syncobj(fd.as_fd(), false)?;
        Ok(Self {
            node: node.clone(),
            handle,
        })
    }
}

pub(super) struct Point(Arc<Timeline>, u64);

impl Point {
    pub fn signal(&self) -> io::Result<()> {
        Card(self.0.node.as_fd()).syncobj_timeline_signal(&[self.0.handle], &[self.1])
    }

    fn notification(&self) -> io::Result<OwnedFd> {
        let fd = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?;
        Card(self.0.node.as_fd()).syncobj_eventfd(self.0.handle, self.1, fd.as_fd(), false)?;
        Ok(fd)
    }

    fn watch(&self, poll: &OwnedFd) -> io::Result<Option<OwnedFd>> {
        // A point may have completed before Commit or not even be submitted yet.
        // Test completion without sleeping. Registration also covers a signal
        // racing with this check.
        let card = Card(self.0.node.as_fd());
        match card.syncobj_timeline_wait(&[self.0.handle], &[self.1], 0, false, true, false) {
            Ok(_) => Ok(None),
            Err(e) if e.raw_os_error() == Some(libc::ETIME) => {
                let fd = self.notification()?;
                watch_acquire(poll, &fd)?;
                Ok(Some(fd))
            }
            Err(e) => Err(e),
        }
    }
}

struct Pending {
    resource: SyncSurface,
    acquire: Option<Point>,
    release: Option<Point>,
}

struct Wait {
    surface: WlSurface,
    client: Client,
    barrier: Barrier,
    _acquire: Point,
    fd: OwnedFd,
}

fn watch_acquire(poll: &OwnedFd, fd: &OwnedFd) -> rustix::io::Result<()> {
    // A concurrent spawn can retain the readable eventfd past Wait's drop.
    // Deliver once, while this Wait still owns its fd number.
    epoll::add(
        poll,
        fd,
        epoll::EventData::new_u64(fd.as_raw_fd() as u64),
        epoll::EventFlags::IN | epoll::EventFlags::ONESHOT,
    )
}

pub(super) struct Sync {
    node: Arc<File>,
    poll: OwnedFd,
    pending: HashMap<WlSurface, Pending>,
    waits: HashMap<u64, Wait>,
}

impl Sync {
    pub fn open(major: u32, minor: u32) -> io::Result<Self> {
        let node = Arc::new(
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(format!("/dev/dri/renderD{minor}"))?,
        );
        if node.metadata()?.rdev() != libc::makedev(major, minor) {
            return Err(io::Error::other("DRM render node mismatch"));
        }
        // Exercise the exact import, eventfd and signal operations before advertising.
        let card = Card(node.as_fd());
        let test = Timeline {
            node: node.clone(),
            handle: card.create_syncobj(false)?,
        };
        let imported = Timeline::import(&node, card.syncobj_to_fd(test.handle, false)?)?;
        let point = Point(Arc::new(imported), 1);
        let notification = point.notification()?;
        point.signal()?;
        card.syncobj_timeline_wait(&[test.handle], &[1], 0, false, false, false)?;
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let mut fds = [PollFd::new(&notification, PollFlags::IN)];
        poll(
            &mut fds,
            Some(&Timespec {
                tv_sec: 0,
                tv_nsec: 50_000_000,
            }),
        )?;
        rustix::io::read(&notification, &mut [0u8; 8])?;
        Ok(Self {
            node,
            poll: epoll::create(epoll::CreateFlags::CLOEXEC)?,
            pending: HashMap::new(),
            waits: HashMap::new(),
        })
    }

    pub fn commit(
        &mut self,
        surface: &WlSurface,
        buffer: &mut BufferUpdate,
    ) -> Result<Option<Barrier>, ()> {
        let Some(pending) = self.pending.get_mut(surface) else {
            return Ok(None);
        };
        let error = |code: sync::Error| {
            pending
                .resource
                .post_error(code, format!("invalid explicit synchronization: {code:?}"));
            Err(())
        };
        let content = match buffer {
            BufferUpdate::Dmabuf(content) => content,
            BufferUpdate::Content(_) => return error(sync::Error::UnsupportedBuffer),
            _ if pending.acquire.is_some() || pending.release.is_some() => {
                return error(sync::Error::NoBuffer);
            }
            _ => return Ok(None),
        };
        let Some(acquire) = pending.acquire.take() else {
            return error(sync::Error::NoAcquirePoint);
        };
        let Some(release) = pending.release.take() else {
            return error(sync::Error::NoReleasePoint);
        };
        if Arc::ptr_eq(&acquire.0, &release.0) && acquire.1 >= release.1 {
            return error(sync::Error::ConflictingPoints);
        }
        content.release = Some(release);
        let fd = match acquire.watch(&self.poll) {
            Ok(None) => return Ok(None),
            Ok(Some(fd)) => fd,
            Err(e) => {
                reject(surface, &format!("cannot watch DRM acquire point: {e}"));
                return Err(());
            }
        };
        let barrier = Barrier::new(false);
        self.waits.insert(
            fd.as_raw_fd() as u64,
            Wait {
                surface: surface.clone(),
                client: surface
                    .client()
                    .expect("explicit sync acquire must retain the committing surface's client"),
                barrier: barrier.clone(),
                fd,
                _acquire: acquire,
            },
        );
        Ok(Some(barrier))
    }

    pub fn destroyed(&mut self, surface: &WlSurface) {
        self.pending.remove(surface);
        // The dead surface cannot be sampled. Let any surviving siblings apply.
        for wait in self.waits.values().filter(|w| w.surface == *surface) {
            if let Err(e) = rustix::io::write(&wait.fd, &1u64.to_ne_bytes()) {
                eprintln!("axial: cancelling destroyed surface acquire: {e}");
            }
        }
    }
}

impl WaylandControl {
    pub fn sync_fd(&self) -> io::Result<Option<OwnedFd>> {
        self.state
            .sync
            .as_ref()
            .map(|s| s.poll.try_clone())
            .transpose()
    }

    pub fn dispatch_sync(&mut self) -> io::Result<()> {
        let sync = self
            .state
            .sync
            .as_mut()
            .expect("syncobj event dispatch requires an initialized acquire poller");
        let mut events = Vec::with_capacity(64);
        epoll::wait(
            &sync.poll,
            rustix::buffer::spare_capacity(&mut events),
            Some(&Default::default()),
        )?;
        let display = self.display.handle();
        for event in events {
            let data = event.data;
            let wait = self
                .state
                .sync
                .as_mut()
                .expect("syncobj poller disappeared while processing acquire events")
                .waits
                .remove(&data.u64())
                .expect("syncobj readiness event has no pending acquire wait");
            wait.barrier.signal();
            ClientState::compositor(&wait.client).blocker_cleared(&mut self.state, &display);
        }
        Ok(())
    }
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Manager, _>(1, ());
}
bind_global!(Manager);

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        manager: &Manager,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let sync = state
            .sync
            .as_mut()
            .expect("syncobj manager request arrived without a DRM sync device");
        match request {
            manager::Request::GetSurface { id, surface } => {
                if sync.pending.contains_key(&surface) {
                    manager.post_error(
                        manager::Error::SurfaceExists,
                        "surface already has explicit sync",
                    );
                    return;
                }
                let resource = init.init(id, surface.clone());
                sync.pending.insert(
                    surface,
                    Pending {
                        resource,
                        acquire: None,
                        release: None,
                    },
                );
            }
            manager::Request::ImportTimeline { id, fd } => match Timeline::import(&sync.node, fd) {
                Ok(timeline) => {
                    init.init(id, Arc::new(timeline));
                }
                Err(e) => manager.post_error(manager::Error::InvalidTimeline, e.to_string()),
            },
            _ => {}
        }
    }
}

smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [TimelineResource: Arc<Timeline>] => super::Ignore);

impl Dispatch<SyncSurface, WlSurface> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &SyncSurface,
        request: sync::Request,
        surface: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let sync = state
            .sync
            .as_mut()
            .expect("syncobj surface request lost the DRM sync device");
        if matches!(request, sync::Request::Destroy) {
            sync.pending.remove(surface);
            return;
        }
        let Some(pending) = sync.pending.get_mut(surface) else {
            resource.post_error(sync::Error::NoSurface, "surface destroyed");
            return;
        };
        let (slot, timeline, hi, lo) = match request {
            sync::Request::SetAcquirePoint {
                timeline,
                point_hi,
                point_lo,
            } => (&mut pending.acquire, timeline, point_hi, point_lo),
            sync::Request::SetReleasePoint {
                timeline,
                point_hi,
                point_lo,
            } => (&mut pending.release, timeline, point_hi, point_lo),
            _ => return,
        };
        let timeline = timeline
            .data::<Arc<Timeline>>()
            .expect("explicit sync point refers to a timeline without an imported DRM handle");
        *slot = Some(Point(timeline.clone(), u64::from(hi) << 32 | u64::from(lo)));
    }
}

#[test]
fn acquire_is_retired_once_even_if_a_child_still_holds_the_eventfd() -> io::Result<()> {
    let poll = epoll::create(epoll::CreateFlags::CLOEXEC)?;
    let fd = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?;
    watch_acquire(&poll, &fd)?;
    // Model a concurrent spawn between fork and exec, before CLOEXEC applies.
    let _inherited = fd.try_clone()?;
    rustix::io::write(&fd, &1u64.to_ne_bytes())?;
    let mut events = Vec::with_capacity(1);
    let mut ready = || -> io::Result<usize> {
        events.clear();
        epoll::wait(
            &poll,
            rustix::buffer::spare_capacity(&mut events),
            Some(&Default::default()),
        )?;
        Ok(events.len())
    };
    assert_eq!(ready()?, 1);
    drop(fd);
    assert_eq!(ready()?, 0);
    Ok(())
}
