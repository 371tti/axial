use std::{
    cell::Cell,
    collections::HashSet,
    mem,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use smithay::{
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum,
        backend::ClientId,
        delegate_dispatch, delegate_global_dispatch,
        protocol::{
            wl_callback::WlCallback,
            wl_compositor::WlCompositor,
            wl_region::WlRegion,
            wl_subcompositor::WlSubcompositor,
            wl_subsurface,
            wl_surface::{self, WlSurface},
        },
    },
    utils::{Buffer, Logical, Point, Size, Transform},
    wayland::{
        compositor::{
            Cacheable, CompositorClientState, CompositorHandler, CompositorState, RegionUserData,
            SubsurfaceUserData, SurfaceAttributes, SurfaceUserData, get_parent, with_states,
        },
        shell::xdg::SurfaceCachedState,
    },
};

use super::{ClientState, ProtocolState, ShmContent, WaylandControl, WlEvent};

const MAX_SURFACES_PER_CLIENT: usize = 1024;
const MAX_SURFACES: usize = 8192;
const MAX_SURFACE_REQUESTS_PER_TURN: usize = 8192;

#[derive(Default)]
pub enum BufferUpdate {
    #[default]
    Unchanged,
    Detached,
    Content(ShmContent),
}

pub struct SurfaceCommit {
    pub surface: WlSurface,
    pub buffer: BufferUpdate,
    pub size: Option<[u32; 2]>,
    pub transform: Transform,
    pub delta: Option<Point<i32, Logical>>,
    pub changed: bool,
}

// Only a client's explicit wl_surface.commit can consume an attachment or
// frame request. Smithay may also run Cacheable::commit when a synchronized
// child's parent applies its tree, without a new commit from the child.
#[derive(Default)]
struct Changes {
    explicit: bool,
    changed: bool,
    buffer: BufferUpdate,
    delta: Option<Point<i32, Logical>>,
    callbacks: Vec<WlCallback>,
}

impl Cacheable for Changes {
    fn commit(&mut self, _: &DisplayHandle) -> Self {
        if !self.explicit {
            return Self::default();
        }
        if let BufferUpdate::Content(content) = &self.buffer {
            content.committed();
        }
        mem::take(self)
    }

    fn merge_into(mut self, current: &mut Self, _: &DisplayHandle) {
        if !matches!(self.buffer, BufferUpdate::Unchanged) {
            current.buffer = self.buffer;
        }
        current.changed |= self.changed;
        current.callbacks.append(&mut self.callbacks);
        if self.delta.is_some() {
            current.delta = self.delta;
        }
    }
}

struct SurfaceInfo {
    client_surfaces: Arc<AtomicUsize>,
    extent: Cell<Option<[u32; 2]>>,
}

impl CompositorHandler for ProtocolState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        let client = surface.client().expect("new surface has a client");
        let count = &client.get_data::<ClientState>().unwrap().surfaces;
        if self.surface_count >= MAX_SURFACES
            || count.load(Ordering::Relaxed) >= MAX_SURFACES_PER_CLIENT
        {
            WaylandControl::reject(surface, "surface limit exceeded");
            return;
        }
        self.surface_count += 1;
        count.fetch_add(1, Ordering::Relaxed);
        with_states(surface, |states| {
            states.data_map.insert_if_missing(|| SurfaceInfo {
                client_surfaces: count.clone(),
                extent: Cell::new(None),
            });
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        let result = with_states(surface, |states| {
            let info = states.data_map.get::<SurfaceInfo>()?;
            let mut attrs = states.cached_state.get::<SurfaceAttributes>();
            let attrs = attrs.current();
            let mut changes = states.cached_state.get::<Changes>();
            let changes = changes.current();
            let previous = info.extent.get();
            let extent = match &changes.buffer {
                BufferUpdate::Content(content) => Some([content.width, content.height]),
                BufferUpdate::Detached => None,
                BufferUpdate::Unchanged => previous,
            };
            // Smithay rejects non-positive scales when the request is received.
            let scale = attrs.buffer_scale as u32;
            if extent.is_some_and(|size| size.iter().any(|n| !n.is_multiple_of(scale))) {
                surface.post_error(
                    wl_surface::Error::InvalidSize,
                    "buffer size is not a multiple of its scale",
                );
                return None;
            }
            info.extent.set(extent);
            let transform = Transform::from(attrs.buffer_transform);
            let size = extent.map(|[w, h]| {
                let size = Size::<u32, Buffer>::from((w, h)).to_logical(scale, transform);
                [size.w, size.h]
            });
            Some((
                SurfaceCommit {
                    surface: surface.clone(),
                    buffer: mem::take(&mut changes.buffer),
                    size,
                    transform,
                    delta: changes.delta.take(),
                    changed: mem::take(&mut changes.changed),
                },
                previous.is_some(),
            ))
        });
        let Some((commit, was_mapped)) = result else {
            return;
        };
        if self.xdg_commit(surface, &commit.buffer, was_mapped) {
            self.events.push(WlEvent::SurfaceCommitted(commit));
        }
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        with_states(surface, |states| {
            if let Some(info) = states.data_map.get::<SurfaceInfo>() {
                self.surface_count -= 1;
                info.client_surfaces.fetch_sub(1, Ordering::Relaxed);
            }
            *states.cached_state.get::<Changes>().pending() = Changes::default();
        });
        self.cleanup_popups();
        self.events.push(WlEvent::SurfaceDestroyed(surface.clone()));
    }
}

delegate_global_dispatch!(ProtocolState: [WlCompositor: ()] => CompositorState);
delegate_global_dispatch!(ProtocolState: [WlSubcompositor: ()] => CompositorState);
delegate_dispatch!(ProtocolState: [WlCompositor: ()] => CompositorState);
delegate_dispatch!(ProtocolState: [WlSubcompositor: ()] => CompositorState);
delegate_dispatch!(ProtocolState: [WlRegion: RegionUserData] => CompositorState);
delegate_dispatch!(ProtocolState: [WlCallback: ()] => CompositorState);

impl Dispatch<WlSurface, SurfaceUserData, ProtocolState> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        surface: &WlSurface,
        request: wl_surface::Request,
        data: &SurfaceUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use wl_surface::Request;
        state.surface_requests += 1;
        if state.surface_requests > MAX_SURFACE_REQUESTS_PER_TURN {
            WaylandControl::reject(surface, "too many surface requests in a single dispatch");
            return;
        }
        match request {
            // All committed buffers are copied in full, so never retain damage lists.
            Request::Damage { .. } | Request::DamageBuffer { .. } => return,
            Request::Attach { buffer, x, y } => {
                if surface.version() >= 5 && (x != 0 || y != 0) {
                    surface.post_error(wl_surface::Error::InvalidOffset, "use wl_surface.offset");
                    return;
                }
                let buffer = match buffer {
                    None => BufferUpdate::Detached,
                    Some(buffer) => match state.shm_leases.attach(buffer) {
                        Ok(content) => BufferUpdate::Content(content),
                        Err(error) => {
                            WaylandControl::reject(surface, &error.to_string());
                            return;
                        }
                    },
                };
                with_states(surface, |states| {
                    let mut changes = states.cached_state.get::<Changes>();
                    let pending = changes.pending();
                    pending.buffer = buffer;
                    pending.changed = true;
                    if surface.version() < 5 {
                        pending.delta = (x != 0 || y != 0).then(|| (x, y).into());
                    }
                });
                return;
            }
            Request::Frame { callback } => {
                let callback = init.init(callback, ());
                with_states(surface, |states| {
                    states
                        .cached_state
                        .get::<Changes>()
                        .pending()
                        .callbacks
                        .push(callback);
                });
                return;
            }
            Request::Offset { x, y } => {
                with_states(surface, |states| {
                    let mut changes = states.cached_state.get::<Changes>();
                    changes.pending().delta = Some((x, y).into());
                    changes.pending().changed = true;
                });
                return;
            }
            Request::SetInputRegion { .. } => with_states(surface, |states| {
                states.cached_state.get::<Changes>().pending().changed = true;
            }),
            Request::SetBufferTransform {
                transform: WEnum::Unknown(_),
            } => {
                surface.post_error(
                    wl_surface::Error::InvalidTransform,
                    "unrecognized buffer transform",
                );
                return;
            }
            Request::Commit => with_states(surface, |states| {
                let mut changes = states.cached_state.get::<Changes>();
                let pending = changes.pending();
                pending.explicit = true;
                let mut attrs = states.cached_state.get::<SurfaceAttributes>();
                let scale = attrs.current().buffer_scale;
                let transform = attrs.current().buffer_transform;
                pending.changed |= attrs.pending().buffer_scale != scale
                    || attrs.pending().buffer_transform != transform;
                let mut xdg = states.cached_state.get::<SurfaceCachedState>();
                let geometry = xdg.current().geometry;
                pending.changed |= xdg.pending().geometry != geometry;
            }),
            _ => {}
        }
        <CompositorState as Dispatch<WlSurface, SurfaceUserData, Self>>::request(
            state, client, surface, request, data, display, init,
        );
    }

    fn destroyed(state: &mut Self, client: ClientId, surface: &WlSurface, data: &SurfaceUserData) {
        <CompositorState as Dispatch<WlSurface, SurfaceUserData, Self>>::destroyed(
            state, client, surface, data,
        );
    }
}

impl Dispatch<wl_subsurface::WlSubsurface, SubsurfaceUserData, ProtocolState> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        subsurface: &wl_subsurface::WlSubsurface,
        request: wl_subsurface::Request,
        data: &SubsurfaceUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use wl_subsurface::Request;
        if matches!(
            request,
            Request::SetPosition { .. } | Request::PlaceAbove { .. } | Request::PlaceBelow { .. }
        ) && let Some(parent) = get_parent(data.surface())
        {
            with_states(&parent, |states| {
                states.cached_state.get::<Changes>().pending().changed = true;
            });
        }
        <CompositorState as Dispatch<_, SubsurfaceUserData, Self>>::request(
            state, client, subsurface, request, data, display, init,
        );
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        sub: &wl_subsurface::WlSubsurface,
        data: &SubsurfaceUserData,
    ) {
        <CompositorState as Dispatch<_, SubsurfaceUserData, Self>>::destroyed(
            state, client, sub, data,
        );
        state
            .events
            .push(WlEvent::SubsurfaceDestroyed(data.surface().clone()));
    }
}

#[derive(Default)]
pub(super) struct Frames {
    visible: HashSet<WlSurface>,
    submitted: Vec<(WlSurface, Vec<WlCallback>)>,
}

impl WaylandControl {
    pub fn has_callbacks(&self) -> bool {
        self.frames.visible.iter().any(|surface| {
            surface.is_alive()
                && with_states(surface, |states| {
                    !states
                        .cached_state
                        .get::<Changes>()
                        .current()
                        .callbacks
                        .is_empty()
                })
        })
    }

    pub fn begin_frame(&mut self, visible: &HashSet<WlSurface>) {
        let frames = &mut self.frames;
        assert!(
            frames.submitted.is_empty(),
            "only one submission is supported"
        );
        for surface in frames.visible.difference(visible) {
            self.output.leave(surface);
        }
        for surface in visible.difference(&frames.visible) {
            self.output.enter(surface);
        }
        frames.visible.clone_from(visible);
        for surface in visible {
            let callbacks = with_states(surface, |states| {
                mem::take(&mut states.cached_state.get::<Changes>().current().callbacks)
            });
            if !callbacks.is_empty() {
                frames.submitted.push((surface.clone(), callbacks));
            }
        }
    }

    pub fn finish_frame(&mut self, timestamp_ms: Option<u32>) {
        for (surface, mut callbacks) in self.frames.submitted.drain(..) {
            if !surface.is_alive() {
                continue;
            }
            if let Some(time) = timestamp_ms {
                for callback in callbacks {
                    callback.done(time);
                }
            } else {
                with_states(&surface, |states| {
                    let mut changes = states.cached_state.get::<Changes>();
                    let current = changes.current();
                    callbacks.append(&mut current.callbacks);
                    current.callbacks = callbacks;
                });
            }
        }
    }
}
