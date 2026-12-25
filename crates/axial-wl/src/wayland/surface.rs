mod background_effect;
pub(super) mod lock;
use std::{
    cell::Cell,
    collections::HashSet,
    mem,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use smithay::{
    backend::allocator::{Buffer as _, Fourcc},
    input::pointer::CursorImageSurfaceData,
    output::Output,
    reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind,
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum,
        backend::ClientId,
        protocol::{
            wl_callback::WlCallback,
            wl_compositor::WlCompositor,
            wl_output,
            wl_region::{self, WlRegion},
            wl_subcompositor::WlSubcompositor,
            wl_surface::{self, WlSurface},
        },
    },
    utils::{Buffer, Logical, Point, Size, Transform},
    wayland::presentation::{PresentationFeedbackCachedState as Feedback, Refresh},
    wayland::{
        alpha_modifier::AlphaModifierSurfaceCachedState,
        compositor::{
            BufferAssignment, Cacheable, CompositorClientState, CompositorHandler, CompositorState,
            RegionAttributes, RegionUserData, SUBSURFACE_ROLE, SurfaceAttributes, SurfaceUserData,
            get_region_attributes, with_states,
        },
        shell::{
            wlr_layer::{Anchor, LAYER_SURFACE_ROLE, LayerSurfaceCachedState},
            xdg::SurfaceCachedState,
        },
        viewporter::{ViewportCachedState, ensure_viewport_valid},
    },
};

use super::{
    CaptureSource, ClientState, DmabufContent, ProtocolState, ShmContent, WaylandControl, WlEvent,
    reject,
};
mod children;
use super::damage;
pub(super) use children::ChildUpdate;
pub use children::surface_position;

const MAX_SURFACES_PER_CLIENT: usize = 1024;
// Leave room in the renderer's 4096 draw items for compositor primitives.
const MAX_SURFACES: usize = 2048;
const MAX_SURFACE_REQUESTS_PER_TURN: usize = 8192;
const MAX_PENDING_CHANGES_PER_CLIENT: usize = 1024;
const MAX_RECTS_PER_REGION: usize = 1024;
const MAX_REGION_RECTS: usize = 65536;

// One reference per queued operation, plus the client's original. Only the
// event loop creates references. Applying or discarding a cached commit
// returns its slot even if the parent or the client has already disappeared.
fn pending_slot(surface: &WlSurface) -> Option<Arc<()>> {
    let client = surface.client()?;
    let slots = &ClientState::get(&client)
        .expect("client has initialized protocol state")
        .pending_changes;
    if Arc::strong_count(slots) > MAX_PENDING_CHANGES_PER_CLIENT {
        reject(surface, "too many unapplied surface updates");
        return None;
    }
    Some(slots.clone())
}

#[derive(Default)]
pub enum BufferUpdate {
    #[default]
    Unchanged,
    Detached,
    Content(ShmContent),
    Dmabuf(Arc<DmabufContent>),
}

bitflags::bitflags! {
    #[derive(Default)]
    struct Change: u8 {
        const PIXELS = 1;
        const APPEARANCE = 2;
        const GEOMETRY = 4;
        const INPUT = 8;
        const FEEDBACK = 16;
        const LIMITS = 32;
    }
}

pub struct SurfaceCommit {
    pub input_changed: bool,
    pub surface: WlSurface,
    pub buffer: BufferUpdate,
    /// Half-open texel bounds. An empty list requires a full update on attach.
    pub damage: smallvec::SmallVec<[[u32; 4]; 1]>,
    pub opacity: f32,
    /// Disjoint rectangles normalized to the committed logical surface.
    pub opaque: Vec<[f32; 4]>,
    pub blur: Vec<[f32; 4]>,
    pub size: Option<[u32; 2]>,
    pub uv: [[f32; 2]; 4],
    pub delta: Option<Point<i32, Logical>>,
}

// Normalize once per commit. Bound the work for adversarial, highly fragmented regions.
fn normalized_region(region: &RegionAttributes, size: [u32; 2]) -> Vec<[f32; 4]> {
    use smithay::{utils::Rectangle, wayland::compositor::RectangleKind};
    let bounds = Rectangle::from_size((size[0] as i32, size[1] as i32).into());
    let mut rects = Vec::new();
    for &(kind, rect) in &region.rects {
        let Some(part) = bounds.intersection(rect) else {
            continue;
        };
        rects = Rectangle::subtract_rects_many_in_place(rects, [part]);
        if matches!(kind, RectangleKind::Add) {
            rects.push(part);
        }
        if rects.len() > 256 {
            return Vec::new();
        }
    }
    let [w, h] = size.map(|n| n as f32);
    rects
        .into_iter()
        .map(|r| {
            [
                r.loc.x as f32 / w,
                r.loc.y as f32 / h,
                r.size.w as f32 / w,
                r.size.h as f32 / h,
            ]
        })
        .collect()
}

// Smithay's shell hooks validate map/ACK and reset the role on unmap. Let
// them see the attachment, then remove it before Smithay can cache/release it.
// Only Axial's shared SHM and DMA-BUF leases own wl_buffer.release.
struct ShellBufferCheck;

pub(super) fn track_shell_buffer(surface: &WlSurface) {
    if with_states(surface, |s| {
        s.data_map.insert_if_missing(|| ShellBufferCheck)
    }) {
        smithay::wayland::compositor::add_pre_commit_hook::<ProtocolState, _>(
            surface,
            |_, _, root| {
                with_states(root, |states| {
                    states
                        .cached_state
                        .get::<SurfaceAttributes>()
                        .pending()
                        .buffer = None
                });
            },
        );
    }
}

struct FrameCallback(WlCallback);

impl Drop for FrameCallback {
    fn drop(&mut self) {
        // done destroys the protocol object. Discarded state must retire it
        // without reporting a frame that was never presented.
        if self.0.is_alive()
            && let Some(handle) = self.0.handle().upgrade()
        {
            let _ = handle.destroy_object::<ProtocolState>(&self.0.id());
        }
    }
}

// Only a client's explicit wl_surface.commit can consume an attachment or
// frame request. Smithay may also run Cacheable::commit when a synchronized
// child's parent applies its tree, without a new commit from the child.
#[derive(Default)]
struct Changes {
    explicit: Option<Arc<()>>,
    feedback: Feedback,
    last_done: Option<Instant>,
    revision: u64,
    changed: Change,
    blur: Option<Arc<RegionAttributes>>,
    buffer: BufferUpdate,
    damage: damage::Damage,
    delta: Option<Point<i32, Logical>>,
    callbacks: Vec<FrameCallback>,
    children: Vec<(ChildUpdate, Arc<()>)>,
    input: Option<Option<RegionAttributes>>,
    opaque: Option<Option<RegionAttributes>>,
    scale: Option<i32>,
    transform: Option<wl_output::Transform>,
}

fn with_pending<T>(surface: &WlSurface, f: impl FnOnce(&mut Changes) -> T) -> T {
    with_states(surface, |states| {
        f(states.cached_state.get::<Changes>().pending())
    })
}

impl Changes {
    fn notify(&mut self, callbacks: Vec<FrameCallback>, now: Instant, time: Duration) {
        self.last_done = Some(now);
        for callback in callbacks {
            callback.0.done(time.as_millis() as u32);
        }
    }
}

impl Cacheable for Changes {
    fn commit(&mut self, _: &DisplayHandle) -> Self {
        if self.explicit.is_none() {
            return Self::default();
        }
        match &self.buffer {
            BufferUpdate::Content(shm) => shm.committed(),
            BufferUpdate::Dmabuf(dmabuf) => dmabuf.committed(),
            BufferUpdate::Unchanged | BufferUpdate::Detached => {}
        }
        mem::take(self)
    }

    fn merge_into(mut self, current: &mut Self, _: &DisplayHandle) {
        if !matches!(self.buffer, BufferUpdate::Unchanged) {
            // A superseded synchronized attachment may have used a different
            // transform. Its intermediate state is gone, so copy the final one in full.
            current.damage = if matches!(current.buffer, BufferUpdate::Unchanged) {
                self.damage
            } else {
                Default::default()
            };
            current.buffer = self.buffer;
        }
        if self.blur.is_some() {
            current.blur = self.blur;
        }
        if self.explicit.is_some() {
            // Replacement also discards older feedback when this commit has none.
            current.revision += 1;
            current.feedback = self.feedback;
        }
        current.changed |= self.changed;
        current.callbacks.append(&mut self.callbacks);
        current.children.append(&mut self.children);
        if self.delta.is_some() {
            current.delta = self.delta;
        }
    }
}

#[derive(Clone, Copy)]
struct BufferInfo {
    size: [u32; 2],
    inverted: bool,
    opaque: bool,
}

struct SurfaceInfo {
    client_surfaces: Arc<AtomicUsize>,
    // Retained across viewport-only commits, after the attachment is consumed.
    buffer: Cell<Option<BufferInfo>>,
    position: Cell<Option<[i32; 2]>>,
    alpha_multiplier: Cell<f32>,
    has_effect: Cell<bool>,
}

impl CompositorHandler for ProtocolState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        ClientState::compositor(client)
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        let client = surface.client().expect("new surface has a client");
        let count = &ClientState::get(&client)
            .expect("client has initialized protocol state")
            .surfaces;
        if self.surface_count >= MAX_SURFACES
            || count.load(Ordering::Relaxed) >= MAX_SURFACES_PER_CLIENT
        {
            reject(surface, "surface limit exceeded");
            return;
        }
        self.surface_count += 1;
        count.fetch_add(1, Ordering::Relaxed);
        with_states(surface, |states| {
            states.data_map.insert_if_missing(|| SurfaceInfo {
                client_surfaces: count.clone(),
                buffer: Cell::new(None),
                position: Cell::new(Some([0; 2])),
                alpha_multiplier: Cell::new(1.0),
                has_effect: Cell::new(false),
            });
        });
    }

    fn new_subsurface(&mut self, surface: &WlSurface, parent: &WlSurface) {
        children::attach(surface, parent);
    }

    fn commit(&mut self, surface: &WlSurface) {
        let result = with_states(surface, |states| {
            let info = states.data_map.get::<SurfaceInfo>()?;
            let mut attrs = states.cached_state.get::<SurfaceAttributes>();
            let attrs = attrs.current();
            let mut changes = states.cached_state.get::<Changes>();
            let changes = changes.current();
            self.child_updates
                .extend(changes.children.drain(..).map(|(op, _)| op));
            let previous = info.buffer.get();
            let buffer = match &changes.buffer {
                BufferUpdate::Content(content) => Some(BufferInfo {
                    size: [content.width, content.height],
                    inverted: false,
                    opaque: matches!(content.format, super::ShmFormat::Xrgb8888),
                }),
                BufferUpdate::Dmabuf(content) => Some(BufferInfo {
                    size: content.size(),
                    inverted: content.dmabuf.y_inverted(),
                    opaque: content.dmabuf.format().code == Fourcc::Xrgb8888,
                }),
                BufferUpdate::Detached => None,
                BufferUpdate::Unchanged => previous,
            };
            // Non-positive scales were rejected at the wl_surface request boundary.
            let scale = attrs.buffer_scale as u32;
            if buffer.is_some_and(|info| info.size.iter().any(|n| !n.is_multiple_of(scale))) {
                surface.post_error(
                    wl_surface::Error::InvalidSize,
                    "buffer size is not a multiple of its scale",
                );
                return None;
            }
            // wl_surface.offset changes the cursor hotspot, including across
            // detach/reattach. Subsurfaces share the same shifted origin.
            if let Some(offset) = changes.delta
                && let Some(cursor) = states.data_map.get::<CursorImageSurfaceData>()
            {
                let mut cursor = cursor.lock().expect("shared state mutex is not poisoned");
                let (Some(x), Some(y)) = (
                    cursor.hotspot.x.checked_sub(offset.x),
                    cursor.hotspot.y.checked_sub(offset.y),
                ) else {
                    surface.post_error(wl_surface::Error::InvalidOffset, "cursor hotspot overflow");
                    return None;
                };
                cursor.hotspot = (x, y).into();
                changes.delta = None;
            }
            info.buffer.set(buffer);
            let mut changed = mem::take(&mut changes.changed);
            self.metadata_changed |= changed.contains(Change::LIMITS);
            changed.remove(Change::LIMITS);
            if previous.map(|b| b.size) != buffer.map(|b| b.size) || changes.delta.is_some() {
                changed.insert(Change::GEOMETRY);
            }
            let alpha = states
                .cached_state
                .get::<AlphaModifierSurfaceCachedState>()
                .current()
                .multiplier_f32()
                .unwrap_or(1.0);
            if info.alpha_multiplier.replace(alpha) != alpha {
                changed.insert(Change::APPEARANCE);
            }
            let transform = Transform::from(attrs.buffer_transform);
            let mut uv = [[0.; 2]; 4];
            let size = if let Some(BufferInfo {
                size: [w, h],
                inverted,
                ..
            }) = buffer
            {
                let logical = Size::<i32, Buffer>::from((w as i32, h as i32))
                    .to_logical(scale as i32, transform);
                if !ensure_viewport_valid(states, logical) {
                    return None;
                }
                let viewport = *states.cached_state.get::<ViewportCachedState>().current();
                let size = viewport.size().unwrap_or(logical);
                if !changed.is_empty() {
                    // wp_viewport crops in surface coordinates, after buffer scale and rotation.
                    let src = viewport
                        .src
                        .unwrap_or_else(|| smithay::utils::Rectangle::from_size(logical.to_f64()));
                    uv = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(x, y)| {
                        let point =
                            Point::from((src.loc.x + x * src.size.w, src.loc.y + y * src.size.h));
                        let p = point.to_buffer(scale as f64, transform, &logical.to_f64());
                        let v = (p.y / f64::from(h)) as f32;
                        [
                            (p.x / f64::from(w)) as f32,
                            if inverted { 1. - v } else { v },
                        ]
                    });
                }
                Some([size.w as u32, size.h as u32])
            } else {
                None
            };
            let damage = mem::take(&mut changes.damage);
            if changed.is_empty() {
                return Some((size, previous.is_some(), None));
            }
            let regions = |region: Option<&RegionAttributes>| {
                region
                    .zip(size)
                    .map_or_else(Vec::new, |(r, size)| normalized_region(r, size))
            };
            let opaque = if buffer.is_some_and(|b| b.opaque) {
                Vec::new()
            } else {
                regions(attrs.opaque_region.as_ref())
            };
            let commit = SurfaceCommit {
                input_changed: changed.intersects(Change::GEOMETRY | Change::INPUT),
                surface: surface.clone(),
                opacity: alpha,
                opaque,
                blur: regions(changes.blur.as_deref()),
                damage: size
                    .zip(buffer)
                    .map(|(size, b)| damage.resolve(size, (b.size, b.inverted), uv))
                    .unwrap_or_default(),
                buffer: mem::take(&mut changes.buffer),
                size,
                uv,
                delta: changes.delta.take(),
            };
            Some((size, previous.is_some(), Some(commit)))
        });
        let Some((size, was_mapped, commit)) = result else {
            return;
        };
        let buffer = commit
            .as_ref()
            .map_or(&BufferUpdate::Unchanged, |c| &c.buffer);
        if self
            .lock
            .as_ref()
            .is_some_and(|l| !l.validate(surface, size))
        {
            return;
        }
        if self.xdg_commit(surface, buffer, was_mapped)
            && self.layer_commit(surface, size.is_some(), was_mapped)
            && let Some(commit) = commit
        {
            self.events.push_back(WlEvent::SurfaceCommitted(commit));
        }
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        self.forget_x11(surface);
        if let Some(sync) = &mut self.sync {
            sync.destroyed(surface);
        }
        self.idle.forget(surface);
        self.foreign.remove_surface(surface);
        with_states(surface, |states| {
            if let Some(info) = states.data_map.get::<SurfaceInfo>() {
                self.surface_count -= 1;
                info.client_surfaces.fetch_sub(1, Ordering::Relaxed);
            }
            // Discard queued commits too. An acquire-blocked attachment will
            // never become current on a dead surface. GPU leases live separately.
            *states.cached_state.get::<Changes>() = Default::default();
        });
        self.remove_layer(surface);
        self.cleanup_popups();
        self.events
            .push_back(WlEvent::SurfaceDestroyed(surface.clone()));
    }
}

impl<U> super::forward::Forward<U> for WlCompositor {}
impl<U> super::forward::Forward<U> for WlSubcompositor {}
impl<U> super::forward::Forward<U> for WlCallback {}

impl Dispatch<WlRegion, RegionUserData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        region: &WlRegion,
        request: wl_region::Request,
        data: &RegionUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        // Each add/subtract appends a rectangle to Smithay's region. Counting
        // protocol objects alone cannot bound a single long-lived region.
        if let wl_region::Request::Add { width, height, .. }
        | wl_region::Request::Subtract { width, height, .. } = request
        {
            // An empty rectangle changes no pixels. Smithay sizes are unsigned in meaning.
            if width <= 0 || height <= 0 {
                return;
            }
            let len = state.region_lengths.entry(region.id()).or_default();
            if *len >= MAX_RECTS_PER_REGION || state.region_rects >= MAX_REGION_RECTS {
                reject(region, "region rectangle limit exceeded");
                return;
            }
            *len += 1;
            state.region_rects += 1;
        }
        smithay::wayland::Dispatch2::request(data, state, client, region, request, display, init);
    }

    fn destroyed(state: &mut Self, _: ClientId, region: &WlRegion, _: &RegionUserData) {
        if let Some(len) = state.region_lengths.remove(&region.id()) {
            state.region_rects -= len;
        }
    }
}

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
            reject(surface, "too many surface requests in a single dispatch");
            return;
        }
        match request {
            Request::Damage {
                x,
                y,
                width,
                height,
            } => {
                return with_pending(surface, |c| c.damage.surface.add(x, y, width, height));
            }
            Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                return with_pending(surface, |c| c.damage.buffer.add(x, y, width, height));
            }
            Request::Attach { buffer, x, y } => {
                if surface.version() >= 5 && (x != 0 || y != 0) {
                    surface.post_error(wl_surface::Error::InvalidOffset, "use wl_surface.offset");
                    return;
                }
                let buffer = match buffer {
                    None => BufferUpdate::Detached,
                    Some(buffer) => {
                        if let Ok(dmabuf) = smithay::wayland::dmabuf::get_dmabuf(&buffer) {
                            BufferUpdate::Dmabuf(
                                state.dmabuf_leases.attach(buffer.clone(), dmabuf.clone()),
                            )
                        } else {
                            match state.shm_leases.attach(buffer) {
                                Ok(content) => BufferUpdate::Content(content),
                                Err(error) => {
                                    reject(surface, &error.to_string());
                                    return;
                                }
                            }
                        }
                    }
                };
                with_states(surface, |states| {
                    let mut changes = states.cached_state.get::<Changes>();
                    let pending = changes.pending();
                    pending.buffer = buffer;
                    pending.changed.insert(Change::PIXELS);
                    if surface.version() < 5 && states.role != Some(SUBSURFACE_ROLE) {
                        pending.delta = (x != 0 || y != 0).then(|| (x, y).into());
                    }
                });
                return;
            }
            Request::Frame { callback } => {
                let callback = init.init(callback, smithay::wayland::GlobalData);
                return with_pending(surface, |c| c.callbacks.push(FrameCallback(callback)));
            }
            Request::Offset { x, y } => {
                with_states(surface, |states| {
                    if states.role == Some(SUBSURFACE_ROLE) {
                        return;
                    }
                    let mut changes = states.cached_state.get::<Changes>();
                    changes.pending().delta = Some((x, y).into());
                    changes.pending().changed.insert(Change::GEOMETRY);
                });
                return;
            }
            // Smithay may snapshot a synchronized child during a parent-only
            // commit. Publish client attributes only on the child's own commit.
            Request::SetInputRegion { region } => {
                let input = region.as_ref().map(get_region_attributes);
                return with_pending(surface, |c| c.input = Some(input));
            }
            Request::SetOpaqueRegion { region } => {
                let opaque = region.as_ref().map(get_region_attributes);
                return with_pending(surface, |c| c.opaque = Some(opaque));
            }
            Request::SetBufferScale { scale } => {
                if scale <= 0 {
                    surface
                        .post_error(wl_surface::Error::InvalidScale, "non-positive buffer scale");
                    return;
                }
                return with_pending(surface, |c| c.scale = Some(scale));
            }
            Request::SetBufferTransform { transform } => {
                let WEnum::Value(transform) = transform else {
                    surface.post_error(
                        wl_surface::Error::InvalidTransform,
                        "unrecognized buffer transform",
                    );
                    return;
                };
                return with_pending(surface, |c| c.transform = Some(transform));
            }
            Request::Commit => {
                let Some(slot) = pending_slot(surface) else {
                    return;
                };
                if let Some(sync) = &mut state.sync {
                    let Ok(barrier) =
                        with_pending(surface, |c| sync.commit(surface, &mut c.buffer))
                    else {
                        return;
                    };
                    if let Some(barrier) = barrier {
                        smithay::wayland::compositor::add_blocker(surface, barrier);
                    }
                }
                with_states(surface, |states| {
                    // Smithay 0.7 keeps its size check after layer.destroy resets
                    // the anchors. Let the remaining wl_surface commits through
                    // (e.g. Qt detaching the buffer) without validating a dead role.
                    if states.role == Some(LAYER_SURFACE_ROLE)
                        && !state.layer_surfaces.contains_key(surface)
                    {
                        states
                            .cached_state
                            .get::<LayerSurfaceCachedState>()
                            .pending()
                            .anchor = Anchor::all();
                    }
                    let mut changes = states.cached_state.get::<Changes>();
                    let pending = changes.pending();
                    pending.explicit = Some(slot);
                    pending.feedback = mem::take(states.cached_state.get::<Feedback>().pending());
                    if !pending.feedback.callbacks.is_empty() {
                        pending.changed.insert(Change::FEEDBACK);
                    }
                    let mut attrs = states.cached_state.get::<SurfaceAttributes>();
                    let attrs = attrs.pending();
                    if states.data_map.get::<ShellBufferCheck>().is_some() {
                        attrs.buffer = match &pending.buffer {
                            BufferUpdate::Content(b) => {
                                Some(BufferAssignment::NewBuffer(b.buffer().clone()))
                            }
                            BufferUpdate::Dmabuf(b) => {
                                Some(BufferAssignment::NewBuffer(b.buffer.clone()))
                            }
                            BufferUpdate::Detached => Some(BufferAssignment::Removed),
                            BufferUpdate::Unchanged => None,
                        };
                    }
                    if let Some(scale) = pending.scale.take() {
                        if attrs.buffer_scale != scale {
                            pending.changed.insert(Change::GEOMETRY);
                        }
                        attrs.buffer_scale = scale;
                    }
                    if let Some(transform) = pending.transform.take() {
                        if attrs.buffer_transform != transform {
                            pending.changed.insert(Change::GEOMETRY);
                        }
                        attrs.buffer_transform = transform;
                    }
                    if let Some(opaque) = pending.opaque.take() {
                        attrs.opaque_region = opaque;
                        pending.changed.insert(Change::APPEARANCE);
                    }
                    if let Some(input) = pending.input.take() {
                        attrs.input_region = input;
                        pending.changed.insert(Change::INPUT);
                    }
                    let mut xdg = states.cached_state.get::<SurfaceCachedState>();
                    let current = *xdg.current();
                    let next = xdg.pending();
                    if next.min_size != current.min_size || next.max_size != current.max_size {
                        pending.changed.insert(Change::LIMITS);
                    }
                    if next.geometry != current.geometry {
                        pending.changed.insert(Change::GEOMETRY);
                    }
                    let mut viewport = states.cached_state.get::<ViewportCachedState>();
                    let current = *viewport.current();
                    if viewport.pending().dst != current.dst
                        || viewport.pending().src != current.src
                    {
                        pending.changed.insert(Change::GEOMETRY);
                    }
                });
            }
            _ => {}
        }
        smithay::wayland::Dispatch2::request(data, state, client, surface, request, display, init);
        state.apply_children(client, display, init);
    }

    fn destroyed(state: &mut Self, client: ClientId, surface: &WlSurface, data: &SurfaceUserData) {
        smithay::wayland::Dispatch2::destroyed(data, state, client, surface);
    }
}

struct Submitted {
    surface: WlSurface,
    revision: u64,
    callbacks: Vec<FrameCallback>,
    feedback: Feedback,
}
type FrameBatch = Vec<Submitted>;

#[derive(Default)]
pub(super) struct Frames {
    submitted: FrameBatch,
    flipping: FrameBatch,
    virtual_output: Option<Output>,
}

/// Membership of the last submitted frame. Only normal surfaces enter wl_output.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FrameSurfaces {
    pub normal: HashSet<WlSurface>,
    pub previews: HashSet<WlSurface>,
}

impl FrameSurfaces {
    /// Visit normal surfaces first so a preview cannot throttle the same content.
    pub fn with_visibility(&self) -> impl Iterator<Item = (&WlSurface, bool)> {
        self.normal
            .iter()
            .map(|s| (s, true))
            .chain(self.previews.iter().map(|s| (s, false)))
    }

    pub fn affected(&self, changed: &HashSet<WlSurface>) -> bool {
        !self.normal.is_disjoint(changed) || !self.previews.is_disjoint(changed)
    }

    pub fn callbacks_requested(&self) -> bool {
        self.any_pending(|c| !c.callbacks.is_empty())
    }

    pub fn presentation_requested(&self) -> bool {
        self.any_pending(|c| !c.feedback.callbacks.is_empty())
    }

    fn any_pending(&self, pending: impl Fn(&Changes) -> bool) -> bool {
        self.normal.iter().chain(&self.previews).any(|s| {
            s.is_alive()
                && with_states(s, |states| {
                    pending(states.cached_state.get::<Changes>().current())
                })
        })
    }
}

impl ProtocolState {
    fn output_membership(&mut self, output: &Output, surface: &WlSurface, entered: bool) {
        if entered {
            output.enter(surface);
        } else {
            output.leave(surface);
        }
        if let Some(top) = self.foreign_toplevel_handles.get_mut(&surface.id()) {
            top.output_changed(output, entered);
        }
    }
}

impl WaylandControl {
    pub fn visible(&self, source: CaptureSource) -> Option<&FrameSurfaces> {
        self.visible.get(&source)
    }

    pub fn begin_frame(
        &mut self,
        source: CaptureSource,
        surfaces: FrameSurfaces,
        physical: &HashSet<WlSurface>,
        due: &HashSet<WlSurface>,
    ) {
        let frames = &mut self.frames[source.output()];
        assert!(
            frames.submitted.is_empty(),
            "only one submission is supported"
        );
        let present = !matches!(source, CaptureSource::Window(_));
        for (surface, normal) in surfaces.with_visibility() {
            // Copies leave callbacks awaiting a physical page flip alone.
            if source.physical().is_none() && physical.contains(surface) {
                continue;
            }
            with_states(surface, |states| {
                let mut changes = states.cached_state.get::<Changes>();
                let current = changes.current();
                // Only frame callbacks are throttled. Feedback follows the exact commit.
                let take = !current.callbacks.is_empty() && (normal || due.contains(surface));
                if take || (present && !current.feedback.callbacks.is_empty()) {
                    frames.submitted.push(Submitted {
                        surface: surface.clone(),
                        revision: current.revision,
                        callbacks: if take {
                            mem::take(&mut current.callbacks)
                        } else {
                            Vec::new()
                        },
                        feedback: if present {
                            mem::take(&mut current.feedback)
                        } else {
                            Feedback::default()
                        },
                    });
                }
            });
        }

        let monitor = match source {
            CaptureSource::Window(_) => return,
            CaptureSource::Physical(i) => self.state.output_globals[i]
                .as_ref()
                .map(|_| self.state.outputs[i].clone()),
            CaptureSource::Virtual(id) => {
                frames.virtual_output = Some(self.state.viewport_outputs[&id].0.clone());
                frames.virtual_output.clone()
            }
        };
        let frame = self.visible.entry(source).or_default();
        let previous = mem::replace(frame, surfaces);
        if let Some(monitor) = monitor {
            let current = &frame.normal;
            for surface in previous.normal.difference(current) {
                self.state.output_membership(&monitor, surface, false);
            }
            for surface in current.difference(&previous.normal) {
                self.state.output_membership(&monitor, surface, true);
            }
        }
    }

    pub(super) fn leave_output(&mut self, source: CaptureSource, monitor: &Output) {
        if let Some(previous) = self.visible.remove(&source) {
            for surface in previous.normal {
                self.state.output_membership(monitor, &surface, false);
            }
        }
    }

    pub fn callback_deadline(
        surface: &WlSurface,
        now: Instant,
        period: Duration,
    ) -> Option<Instant> {
        if !surface.is_alive() {
            return None;
        }
        with_states(surface, |states| {
            let mut changes = states.cached_state.get::<Changes>();
            let current = changes.current();
            if current.callbacks.is_empty() {
                return None;
            }
            Some(current.last_done.map_or(now, |last| last + period))
        })
    }

    /// Advance only wl_surface.frame on unchanged content. Feedback and buffer
    /// ownership always stay with the real render/presentation path.
    pub fn finish_idle_callbacks(surface: &WlSurface, now: Instant) {
        let at: Duration = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .into();
        with_states(surface, |states| {
            let mut changes = states.cached_state.get::<Changes>();
            let current = changes.current();
            let callbacks = mem::take(&mut current.callbacks);
            current.notify(callbacks, now, at);
        });
    }

    pub fn queue_flip(&mut self, output: usize) {
        let frames = &mut self.frames[output];
        debug_assert!(frames.flipping.is_empty());
        mem::swap(&mut frames.flipping, &mut frames.submitted);
    }

    pub fn finish_flip(&mut self, output: usize, time: Duration, sequence: u32) {
        let monitor = &self.state.outputs[output];
        let rate = monitor
            .current_mode()
            .expect("output has a current mode")
            .refresh as u64;
        let refresh = Refresh::fixed(Duration::from_nanos(1_000_000_000_000 / rate));
        Self::resolve(
            &mut self.frames[output].flipping,
            monitor,
            Some(time),
            refresh,
            sequence as u64,
            Kind::Vsync | Kind::HwCompletion,
        );
    }

    pub fn finish_frame(&mut self, output: usize, time: Option<Duration>) {
        let frames = &mut self.frames[output];
        let capture = frames.virtual_output.take();
        let monitor = capture.as_ref().unwrap_or(&self.state.outputs[output]);
        Self::resolve(
            &mut frames.submitted,
            monitor,
            time,
            Refresh::Unknown,
            0,
            Kind::empty(),
        );
    }

    fn resolve(
        batch: &mut FrameBatch,
        monitor: &Output,
        time: Option<Duration>,
        refresh: Refresh,
        seq: u64,
        flags: Kind,
    ) {
        for Submitted {
            surface,
            revision,
            mut callbacks,
            mut feedback,
        } in batch.drain(..)
        {
            if !surface.is_alive() {
                continue;
            }
            if let Some(time) = time {
                if !callbacks.is_empty() {
                    with_states(&surface, |states| {
                        states.cached_state.get::<Changes>().current().notify(
                            callbacks,
                            Instant::now(),
                            time,
                        )
                    });
                }
                for request in feedback.callbacks.drain(..) {
                    request.presented(monitor, time, refresh, seq, flags);
                }
            } else {
                with_states(&surface, |states| {
                    let mut changes = states.cached_state.get::<Changes>();
                    let current = changes.current();
                    callbacks.append(&mut current.callbacks);
                    current.callbacks = callbacks;
                    if current.revision == revision {
                        current.feedback = feedback;
                    }
                });
            }
        }
    }
}
