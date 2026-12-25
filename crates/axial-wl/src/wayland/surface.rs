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
    ClientState, DmabufContent, ProtocolState, ShmContent, WaylandControl, WlEvent, reject,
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

pub struct SurfaceCommit {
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
    changed: bool,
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
        if let BufferUpdate::Content(content) = &self.buffer {
            content.committed();
        }
        if let BufferUpdate::Dmabuf(content) = &self.buffer {
            content.committed();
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

struct SurfaceInfo {
    client_surfaces: Arc<AtomicUsize>,
    // Retained across viewport-only commits, after the attachment is consumed.
    buffer: Cell<Option<([u32; 2], bool)>>,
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
                BufferUpdate::Content(content) => Some(([content.width, content.height], false)),
                BufferUpdate::Dmabuf(content) => {
                    Some((content.size(), content.dmabuf.y_inverted()))
                }
                BufferUpdate::Detached => None,
                BufferUpdate::Unchanged => previous,
            };
            // Non-positive scales were rejected at the wl_surface request boundary.
            let scale = attrs.buffer_scale as u32;
            if buffer.is_some_and(|(size, _)| size.iter().any(|n| !n.is_multiple_of(scale))) {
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
            let transform = Transform::from(attrs.buffer_transform);
            let mut uv = [[0.; 2]; 4];
            let size = if let Some(([w, h], inverted)) = buffer {
                let logical = Size::<i32, Buffer>::from((w as i32, h as i32))
                    .to_logical(scale as i32, transform);
                if !ensure_viewport_valid(states, logical) {
                    return None;
                }
                let viewport = *states.cached_state.get::<ViewportCachedState>().current();
                let size = viewport.size().unwrap_or(logical);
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
                Some([size.w as u32, size.h as u32])
            } else {
                None
            };
            let mut changed = mem::take(&mut changes.changed);
            let alpha = states
                .cached_state
                .get::<AlphaModifierSurfaceCachedState>()
                .current()
                .multiplier_f32()
                .unwrap_or(1.0);
            if info.alpha_multiplier.replace(alpha) != alpha {
                changed = true;
            }
            let regions = |region: Option<&RegionAttributes>| {
                region
                    .zip(size)
                    .filter(|_| changed)
                    .map_or_else(Vec::new, |(r, size)| normalized_region(r, size))
            };
            Some((
                SurfaceCommit {
                    surface: surface.clone(),
                    opacity: alpha,
                    opaque: regions(attrs.opaque_region.as_ref()),
                    blur: regions(changes.blur.as_deref()),
                    damage: size
                        .zip(buffer)
                        .map(|(size, buffer)| {
                            mem::take(&mut changes.damage).resolve(size, buffer, uv)
                        })
                        .unwrap_or_default(),
                    buffer: mem::take(&mut changes.buffer),
                    size,
                    uv,
                    delta: changes.delta.take(),
                },
                changed,
                previous.is_some(),
            ))
        });
        let Some((commit, changed, was_mapped)) = result else {
            return;
        };
        if self
            .lock
            .as_ref()
            .is_some_and(|l| !l.validate(surface, commit.size))
        {
            return;
        }
        if self.xdg_commit(surface, &commit.buffer, was_mapped)
            && self.layer_commit(surface, commit.size.is_some(), was_mapped)
            && changed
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
            }
            | Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                let buffer = matches!(request, Request::DamageBuffer { .. });
                with_states(surface, |states| {
                    states
                        .cached_state
                        .get::<Changes>()
                        .pending()
                        .damage
                        .add(buffer, x, y, width, height);
                });
                return;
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
                    pending.changed = true;
                    if surface.version() < 5 && states.role != Some(SUBSURFACE_ROLE) {
                        pending.delta = (x != 0 || y != 0).then(|| (x, y).into());
                    }
                });
                return;
            }
            Request::Frame { callback } => {
                let callback = init.init(callback, smithay::wayland::GlobalData);
                with_states(surface, |states| {
                    states
                        .cached_state
                        .get::<Changes>()
                        .pending()
                        .callbacks
                        .push(FrameCallback(callback));
                });
                return;
            }
            Request::Offset { x, y } => {
                with_states(surface, |states| {
                    if states.role == Some(SUBSURFACE_ROLE) {
                        return;
                    }
                    let mut changes = states.cached_state.get::<Changes>();
                    changes.pending().delta = Some((x, y).into());
                    changes.pending().changed = true;
                });
                return;
            }
            // Smithay may snapshot a synchronized child during a parent-only
            // commit. Publish client attributes only on the child's own commit.
            Request::SetInputRegion { region } => {
                let input = region.as_ref().map(get_region_attributes);
                with_states(surface, |states| {
                    states.cached_state.get::<Changes>().pending().input = Some(input);
                });
                return;
            }
            Request::SetOpaqueRegion { region } => {
                let opaque = region.as_ref().map(get_region_attributes);
                with_states(surface, |states| {
                    states.cached_state.get::<Changes>().pending().opaque = Some(opaque);
                });
                return;
            }
            Request::SetBufferScale { scale } => {
                if scale <= 0 {
                    surface
                        .post_error(wl_surface::Error::InvalidScale, "non-positive buffer scale");
                    return;
                }
                with_states(surface, |states| {
                    states.cached_state.get::<Changes>().pending().scale = Some(scale);
                });
                return;
            }
            Request::SetBufferTransform { transform } => {
                let WEnum::Value(transform) = transform else {
                    surface.post_error(
                        wl_surface::Error::InvalidTransform,
                        "unrecognized buffer transform",
                    );
                    return;
                };
                with_states(surface, |states| {
                    states.cached_state.get::<Changes>().pending().transform = Some(transform);
                });
                return;
            }
            Request::Commit => {
                let Some(slot) = pending_slot(surface) else {
                    return;
                };
                if let Some(sync) = &mut state.sync {
                    let Ok(barrier) = with_states(surface, |states| {
                        sync.commit(
                            surface,
                            &mut states.cached_state.get::<Changes>().pending().buffer,
                        )
                    }) else {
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
                    pending.changed |= !pending.feedback.callbacks.is_empty();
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
                        pending.changed |= attrs.buffer_scale != scale;
                        attrs.buffer_scale = scale;
                    }
                    if let Some(transform) = pending.transform.take() {
                        pending.changed |= attrs.buffer_transform != transform;
                        attrs.buffer_transform = transform;
                    }
                    if let Some(opaque) = pending.opaque.take() {
                        attrs.opaque_region = opaque;
                        pending.changed = true;
                    }
                    if let Some(input) = pending.input.take() {
                        attrs.input_region = input;
                        pending.changed = true;
                    }
                    let mut xdg = states.cached_state.get::<SurfaceCachedState>();
                    let geometry = xdg.current().geometry;
                    pending.changed |= xdg.pending().geometry != geometry;
                    let mut viewport = states.cached_state.get::<ViewportCachedState>();
                    let current = *viewport.current();
                    pending.changed |= viewport.pending().dst != current.dst
                        || viewport.pending().src != current.src;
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

impl WaylandControl {
    pub fn callbacks_requested(&self, surfaces: &HashSet<WlSurface>) -> bool {
        surfaces.iter().any(|surface| {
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

    pub fn presentation_requested<'a>(mut surfaces: impl Iterator<Item = &'a WlSurface>) -> bool {
        surfaces.any(|s| {
            with_states(s, |states| {
                !states
                    .cached_state
                    .get::<Changes>()
                    .current()
                    .feedback
                    .callbacks
                    .is_empty()
            })
        })
    }

    pub fn begin_frame(&mut self, output: usize, visible: HashSet<WlSurface>) {
        let frames = &mut self.frames[output];
        assert!(
            frames.submitted.is_empty(),
            "only one submission is supported"
        );
        Self::collect_callbacks(&mut frames.submitted, visible.iter(), true, |_| true);
        if self.state.output_globals[output].is_some() {
            self.update_membership(self.state.outputs[output].clone(), visible);
        }
    }

    pub(super) fn update_membership(&mut self, monitor: Output, visible: HashSet<WlSurface>) {
        let previous = self.visible.remove(&monitor).unwrap_or_default();
        for (surface, entered) in previous
            .difference(&visible)
            .map(|s| (s, false))
            .chain(visible.difference(&previous).map(|s| (s, true)))
        {
            if entered {
                monitor.enter(surface);
            } else {
                monitor.leave(surface);
            }
            if let Some(top) = self.state.foreign_toplevel_handles.get_mut(&surface.id()) {
                top.output_changed(&monitor, entered);
            }
        }
        if !visible.is_empty() {
            self.visible.insert(monitor, visible);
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

    pub fn begin_previews(
        &mut self,
        output: usize,
        previews: &HashSet<WlSurface>,
        due: &HashSet<WlSurface>,
    ) {
        Self::collect_callbacks(
            &mut self.frames[output].submitted,
            previews.iter(),
            true,
            |s| due.contains(s),
        );
    }

    pub fn begin_virtual_frame(
        &mut self,
        id: usize,
        visible: HashSet<WlSurface>,
        previews: &HashSet<WlSurface>,
        physical: &HashSet<WlSurface>,
        due: &HashSet<WlSurface>,
    ) {
        let frames = &mut self.frames[0];
        let monitor = self.state.viewport_outputs[&id].0.clone();
        frames.virtual_output = Some(monitor.clone());
        // A capture must not consume an update awaiting a physical page flip.
        Self::collect_callbacks(
            &mut frames.submitted,
            visible.difference(physical),
            true,
            |_| true,
        );
        Self::collect_callbacks(
            &mut frames.submitted,
            previews.difference(physical),
            true,
            |s| due.contains(s),
        );
        self.update_membership(monitor, visible);
    }

    pub fn begin_window_frame(
        &mut self,
        visible: &HashSet<WlSurface>,
        physical: &HashSet<WlSurface>,
    ) {
        // A window copy has no wl_output to report as presentation feedback.
        Self::collect_callbacks(
            &mut self.frames[0].submitted,
            visible.difference(physical),
            false,
            |_| true,
        );
    }

    fn collect_callbacks<'a>(
        submitted: &mut FrameBatch,
        visible: impl Iterator<Item = &'a WlSurface>,
        present: bool,
        notify: impl Fn(&WlSurface) -> bool,
    ) {
        for surface in visible {
            with_states(surface, |states| {
                let mut changes = states.cached_state.get::<Changes>();
                let current = changes.current();
                // Throttling affects wl_surface.frame only. Presentation feedback
                // still belongs to the exact commit included in this submission.
                let take = !current.callbacks.is_empty() && notify(surface);
                if take || (present && !current.feedback.callbacks.is_empty()) {
                    submitted.push(Submitted {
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
