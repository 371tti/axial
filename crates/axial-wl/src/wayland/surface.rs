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
            RegionAttributes, RegionUserData, SUBSURFACE_ROLE, SurfaceAttributes, SurfaceData,
            SurfaceUserData, get_region_attributes, with_states,
        },
        shell::{
            wlr_layer::{Anchor, LAYER_SURFACE_ROLE, LayerSurfaceCachedState},
            xdg::SurfaceCachedState,
        },
        viewporter::{ViewportCachedState, ensure_viewport_valid},
    },
};

use super::{
    CaptureSource, ClientState, ProtocolState, ShmContent, WaylandControl, WlEvent,
    dmabuf::DmabufAttachment, reject,
};
mod children;
use super::damage;
use children::ChildUpdate;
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
        .expect("pending surface update belongs to a client without change accounting")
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
    Dmabuf(DmabufAttachment),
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
    /// Last callback sent before the client committed this attachment. A fence
    /// can defer application until after a newer callback has already been sent.
    pub after_callback: Option<Instant>,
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

struct Callback(WlCallback);

impl Drop for Callback {
    fn drop(&mut self) {
        // done destroys the protocol object. Also retire discarded frame
        // requests and release requests that were never committed.
        if self.0.is_alive()
            && let Some(handle) = self.0.handle().upgrade()
        {
            let _ = handle.destroy_object::<ProtocolState>(&self.0.id());
        }
    }
}

// A release belongs to one committed use, including when Smithay discards
// that update before it ever reaches the renderer.
#[derive(Default)]
pub(super) struct Releases(Vec<Callback>);

impl Releases {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Releases {
    fn drop(&mut self) {
        for callback in &self.0 {
            callback.0.done(0);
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
    image_pending: bool,
    after_callback: Option<Instant>,
    revision: u64,
    changed: Change,
    blur: Option<Arc<RegionAttributes>>,
    buffer: BufferUpdate,
    damage: damage::Damage,
    delta: Option<Point<i32, Logical>>,
    callbacks: Vec<Callback>,
    releases: Vec<Callback>,
    children: Vec<(ChildUpdate, Arc<()>)>,
    input: Option<Option<RegionAttributes>>,
    opaque: Option<Option<RegionAttributes>>,
    scale: Option<i32>,
    transform: Option<wl_output::Transform>,
}

fn with_pending<T>(surface: &WlSurface, f: impl FnOnce(&mut Changes, &SurfaceData) -> T) -> T {
    with_states(surface, |states| {
        f(states.cached_state.get::<Changes>().pending(), states)
    })
}

fn with_current<T>(surface: &WlSurface, f: impl FnOnce(&mut Changes) -> T) -> T {
    with_states(surface, |states| {
        f(states.cached_state.get::<Changes>().current())
    })
}

impl Changes {
    // Publish attributes only for the child's own commit. Smithay can also
    // snapshot a synchronized child when just its parent commits.
    fn prepare(&mut self, states: &SurfaceData, slot: Arc<()>) {
        self.explicit = Some(slot);
        self.feedback = mem::take(states.cached_state.get::<Feedback>().pending());
        if !self.feedback.callbacks.is_empty() {
            self.changed.insert(Change::FEEDBACK);
        }
        let mut attrs = states.cached_state.get::<SurfaceAttributes>();
        let attrs = attrs.pending();
        if states.data_map.get::<ShellBufferCheck>().is_some() {
            attrs.buffer = match &self.buffer {
                BufferUpdate::Content(b) => Some(BufferAssignment::NewBuffer(b.buffer().clone())),
                BufferUpdate::Dmabuf(b) => {
                    Some(BufferAssignment::NewBuffer(b.content.buffer.clone()))
                }
                BufferUpdate::Detached => Some(BufferAssignment::Removed),
                BufferUpdate::Unchanged => None,
            };
        }
        if let Some(opaque) = self.opaque.take() {
            attrs.opaque_region = opaque;
            self.changed.insert(Change::APPEARANCE);
        }
        if let Some(input) = self.input.take() {
            attrs.input_region = input;
            self.changed.insert(Change::INPUT);
        }
        let scale = self.scale.take().unwrap_or(attrs.buffer_scale);
        let transform = self.transform.take().unwrap_or(attrs.buffer_transform);
        let mut xdg = states.cached_state.get::<SurfaceCachedState>();
        let current = *xdg.current();
        let next = xdg.pending();
        if (next.min_size, next.max_size) != (current.min_size, current.max_size) {
            self.changed.insert(Change::LIMITS);
        }
        let mut viewport = states.cached_state.get::<ViewportCachedState>();
        let before = *viewport.current();
        let after = viewport.pending();
        if scale != attrs.buffer_scale
            || transform != attrs.buffer_transform
            || next.geometry != current.geometry
            || before.dst != after.dst
            || before.src != after.src
        {
            self.changed.insert(Change::GEOMETRY);
        }
        attrs.buffer_scale = scale;
        attrs.buffer_transform = transform;
    }
}

// Requests stay in commit order on the surface. A grant covers only the
// prefix known at selection, independent of the order of later page flips.
pub(super) struct Grant {
    count: usize,
    updated: bool,
    last_done: Option<Instant>,
}

impl ProtocolState {
    fn grant(&mut self, surface: &WlSurface, current: &Changes, updated: bool) {
        if current.callbacks.is_empty() {
            return;
        }
        let grant = self.grants.entry(surface.clone()).or_insert(Grant {
            count: 0,
            updated: false,
            last_done: current.last_done,
        });
        grant.count = current.callbacks.len();
        grant.updated |= updated;
    }

    fn confirm(&mut self, surface: &WlSurface, current: &mut Changes) {
        if mem::take(&mut current.image_pending) {
            self.grant(surface, current, true);
        }
    }
}

impl Cacheable for Changes {
    fn commit(&mut self, _: &DisplayHandle) -> Self {
        if self.explicit.is_none() {
            return Self::default();
        }
        let releases = Releases(mem::take(&mut self.releases));
        match &mut self.buffer {
            BufferUpdate::Content(shm) => shm.committed(releases),
            BufferUpdate::Dmabuf(dmabuf) => dmabuf.committed(releases),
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
            current.after_callback = self.after_callback;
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
        current.delta = self.delta.or(current.delta);
    }
}

#[derive(Clone, Copy)]
struct BufferInfo {
    size: [u32; 2],
    inverted: bool,
    opaque: bool,
}

impl BufferUpdate {
    fn info(&self, previous: Option<BufferInfo>) -> Option<BufferInfo> {
        match self {
            Self::Unchanged => previous,
            Self::Detached => None,
            Self::Content(b) => Some(BufferInfo {
                size: [b.width, b.height],
                inverted: false,
                opaque: matches!(b.format, super::ShmFormat::Xrgb8888),
            }),
            Self::Dmabuf(b) => Some(BufferInfo {
                size: b.content.size(),
                inverted: b.content.dmabuf.y_inverted(),
                opaque: b.content.dmabuf.format().code == Fourcc::Xrgb8888,
            }),
        }
    }
}

impl BufferInfo {
    // wp_viewport crops in surface coordinates, after scale and rotation.
    fn project(
        self,
        surface: &WlSurface,
        states: &SurfaceData,
        attrs: &SurfaceAttributes,
        draw: bool,
    ) -> Option<([u32; 2], [[f32; 2]; 4])> {
        let scale = attrs.buffer_scale;
        if self.size.iter().any(|n| !n.is_multiple_of(scale as u32)) {
            surface.post_error(
                wl_surface::Error::InvalidSize,
                "buffer size is not a multiple of its scale",
            );
            return None;
        }
        let [w, h] = self.size;
        let transform = Transform::from(attrs.buffer_transform);
        let logical = Size::<i32, Buffer>::from((w as i32, h as i32)).to_logical(scale, transform);
        if !ensure_viewport_valid(states, logical) {
            return None;
        }
        let viewport = *states.cached_state.get::<ViewportCachedState>().current();
        let size = viewport.size().unwrap_or(logical);
        let size = [size.w as u32, size.h as u32];
        if !draw {
            return Some((size, [[0.; 2]; 4]));
        }
        let logical = logical.to_f64();
        let src = viewport
            .src
            .unwrap_or_else(|| smithay::utils::Rectangle::from_size(logical));
        let uv = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(x, y)| {
            let point = Point::from((src.loc.x + x * src.size.w, src.loc.y + y * src.size.h));
            let p = point.to_buffer(f64::from(scale), transform, &logical);
            let v = (p.y / f64::from(h)) as f32;
            [
                (p.x / f64::from(w)) as f32,
                if self.inverted { 1. - v } else { v },
            ]
        });
        Some((size, uv))
    }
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
        let client = surface
            .client()
            .expect("new wl_surface has no owning client");
        let count = &ClientState::get(&client)
            .expect("new wl_surface belongs to a client without surface accounting")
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
        // A shared surface can appear on several Viewports. Each applies its own zoom and rotation.
        if surface.version() >= wl_surface::EVT_PREFERRED_BUFFER_SCALE_SINCE {
            surface.preferred_buffer_scale(1);
            surface.preferred_buffer_transform(wl_output::Transform::Normal);
        }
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
            let children = mem::take(&mut changes.children);
            let previous = info.buffer.get();
            let buffer = changes.buffer.info(previous);
            // wl_surface.offset changes the cursor hotspot, including across
            // detach/reattach. Subsurfaces share the same shifted origin.
            if let Some(offset) = changes.delta
                && let Some(cursor) = states.data_map.get::<CursorImageSurfaceData>()
            {
                let mut cursor = cursor
                    .lock()
                    .expect("cursor hotspot lock poisoned while applying wl_surface offset");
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
            let (size, uv) = match buffer {
                Some(b) => {
                    let (size, uv) = b.project(surface, states, attrs, !changed.is_empty())?;
                    (Some(size), uv)
                }
                None => (None, [[0.; 2]; 4]),
            };
            info.buffer.set(buffer);
            changes.image_pending |=
                changed.intersects(Change::PIXELS | Change::APPEARANCE | Change::GEOMETRY);
            if !changes.callbacks.is_empty() {
                self.pending_callbacks.insert(surface.clone());
                // A callback-only commit can reuse a previously selected image.
                if !changes.image_pending {
                    self.grant(surface, changes, false);
                }
            }
            let damage = mem::take(&mut changes.damage);
            if changed.is_empty() {
                return Some((size, previous.is_some(), None, children));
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
                after_callback: changes.after_callback.take(),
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
            Some((size, previous.is_some(), Some(commit), children))
        });
        let Some((size, was_mapped, commit, children)) = result else {
            return;
        };
        if self
            .lock
            .as_ref()
            .is_some_and(|l| !l.validate(surface, size))
        {
            return;
        }
        // Restacking locks the parent again. Apply here, outside with_states,
        // even when a fence released this commit after request dispatch.
        for (op, _) in children {
            op.apply();
        }
        if self.xdg_commit(surface, size.is_some(), was_mapped)
            && self.layer_commit(surface, size.is_some(), was_mapped)
            && let Some(commit) = commit
        {
            self.events.push_back(WlEvent::SurfaceCommitted(commit));
        }
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        self.drags.detach(surface);
        self.pending_callbacks.remove(surface);
        self.grants.remove(surface);
        self.forget_x11(surface);
        if let Some(sync) = &mut self.sync {
            sync.destroyed(surface);
        }
        self.idle.forget(surface);
        self.remove_foreign_surface(surface);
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
                return with_pending(surface, |c, _| c.damage.surface.add(x, y, width, height));
            }
            Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                return with_pending(surface, |c, _| c.damage.buffer.add(x, y, width, height));
            }
            Request::Attach { buffer, x, y } => {
                if surface.version() >= 5 && (x != 0 || y != 0) {
                    surface.post_error(wl_surface::Error::InvalidOffset, "use wl_surface.offset");
                    return;
                }
                let buffer = match buffer {
                    None => BufferUpdate::Detached,
                    Some(buffer) => match smithay::wayland::dmabuf::get_dmabuf(&buffer).cloned() {
                        Ok(dmabuf) => BufferUpdate::Dmabuf(DmabufAttachment::new(
                            state.dmabuf_leases.attach(buffer, dmabuf),
                        )),
                        Err(_) => match state.shm_leases.attach(buffer) {
                            Ok(content) => BufferUpdate::Content(content),
                            Err(error) => return reject(surface, &error.to_string()),
                        },
                    },
                };
                return with_pending(surface, |c, states| {
                    c.buffer = buffer;
                    c.changed.insert(Change::PIXELS);
                    if surface.version() < 5 && states.role != Some(SUBSURFACE_ROLE) {
                        c.delta = (x != 0 || y != 0).then(|| (x, y).into());
                    }
                });
            }
            Request::Frame { callback } => {
                let callback = init.init(callback, smithay::wayland::GlobalData);
                return with_pending(surface, |c, _| c.callbacks.push(Callback(callback)));
            }
            Request::GetRelease { callback } => {
                let callback = init.init(callback, smithay::wayland::GlobalData);
                return with_pending(surface, |c, _| c.releases.push(Callback(callback)));
            }
            Request::Offset { x, y } => {
                return with_pending(surface, |c, states| {
                    if states.role != Some(SUBSURFACE_ROLE) {
                        c.delta = Some((x, y).into());
                        c.changed.insert(Change::GEOMETRY);
                    }
                });
            }
            Request::SetInputRegion { region } => {
                let input = region.as_ref().map(get_region_attributes);
                return with_pending(surface, |c, _| c.input = Some(input));
            }
            Request::SetOpaqueRegion { region } => {
                let opaque = region.as_ref().map(get_region_attributes);
                return with_pending(surface, |c, _| c.opaque = Some(opaque));
            }
            Request::SetBufferScale { scale } => {
                if scale <= 0 {
                    surface
                        .post_error(wl_surface::Error::InvalidScale, "non-positive buffer scale");
                    return;
                }
                return with_pending(surface, |c, _| c.scale = Some(scale));
            }
            Request::SetBufferTransform { transform } => {
                let WEnum::Value(transform) = transform else {
                    surface.post_error(
                        wl_surface::Error::InvalidTransform,
                        "unrecognized buffer transform",
                    );
                    return;
                };
                return with_pending(surface, |c, _| c.transform = Some(transform));
            }
            Request::Commit => {
                let Some(slot) = pending_slot(surface) else {
                    return;
                };
                let Ok(barrier) = with_states(surface, |states| {
                    let mut cache = states.cached_state.get::<Changes>();
                    let sent = cache.current().last_done;
                    let changes = cache.pending();
                    if matches!(
                        changes.buffer,
                        BufferUpdate::Content(_) | BufferUpdate::Dmabuf(_)
                    ) {
                        changes.after_callback = sent;
                    } else if !changes.releases.is_empty() {
                        surface.post_error(
                            wl_surface::Error::NoBuffer,
                            "get_release requires a non-null buffer in the same commit",
                        );
                        return Err(());
                    }
                    let barrier = match &mut state.sync {
                        Some(sync) => sync.commit(surface, &mut changes.buffer)?,
                        None => None,
                    };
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
                    changes.prepare(states, slot);
                    Ok(barrier)
                }) else {
                    return;
                };
                if let Some(barrier) = barrier {
                    smithay::wayland::compositor::add_blocker(surface, barrier);
                }
            }
            _ => {}
        }
        smithay::wayland::Dispatch2::request(data, state, client, surface, request, display, init);
    }

    fn destroyed(state: &mut Self, client: ClientId, surface: &WlSurface, data: &SurfaceUserData) {
        smithay::wayland::Dispatch2::destroyed(data, state, client, surface);
    }
}

struct Submitted {
    surface: WlSurface,
    revision: u64,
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
    fn iter(&self) -> impl Iterator<Item = &WlSurface> {
        self.normal.union(&self.previews).filter(|s| s.is_alive())
    }

    pub fn affected(&self, changed: &HashSet<WlSurface>) -> bool {
        !self.normal.is_disjoint(changed) || !self.previews.is_disjoint(changed)
    }

    pub fn presentation_requested(&self) -> bool {
        self.iter()
            .any(|s| with_current(s, |changes| !changes.feedback.callbacks.is_empty()))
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

    pub fn visible_on_output(&self, surface: &WlSurface) -> bool {
        (0..self.state.outputs.len()).any(|i| {
            self.visible(CaptureSource::Physical(i))
                .is_some_and(|frame| {
                    frame.normal.contains(surface) || frame.previews.contains(surface)
                })
        })
    }

    /// The renderer found the selected image already on screen.
    pub fn unchanged(&mut self, surfaces: &FrameSurfaces) {
        for surface in surfaces.iter() {
            with_current(surface, |current| self.state.confirm(surface, current));
        }
    }

    /// Call after successful submission, before dispatching any more commits.
    pub fn begin_frame(&mut self, source: CaptureSource, surfaces: FrameSurfaces) {
        let output = source.output();
        assert!(
            self.state.outputs[output].frames.submitted.is_empty(),
            "output {output} still has outstanding feedback from the previous submission"
        );
        // A copy can confirm the image but cannot claim a monitor's feedback.
        if matches!(source, CaptureSource::Window(_) | CaptureSource::Cursor(_)) {
            self.unchanged(&surfaces);
            return;
        }
        let monitor = self.state.monitor(source).cloned();
        if matches!(source, CaptureSource::Virtual(_)) {
            self.state.outputs[output].frames.virtual_output = monitor.clone();
        }
        for surface in surfaces.iter() {
            with_current(surface, |current| {
                self.state.confirm(surface, current);
                if !current.feedback.callbacks.is_empty()
                    && (source.physical().is_some() || !self.visible_on_output(surface))
                {
                    self.state.outputs[output].frames.submitted.push(Submitted {
                        surface: surface.clone(),
                        revision: current.revision,
                        feedback: mem::take(&mut current.feedback),
                    });
                }
            });
        }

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

    pub fn has_grants(&self) -> bool {
        !self.state.grants.is_empty()
    }

    /// Include requests still awaiting image selection. Intersect the sets
    /// without locking idle surfaces, visiting normal views before previews.
    pub fn pending_callbacks<'a>(
        &'a self,
        visible: &'a FrameSurfaces,
    ) -> impl Iterator<Item = (&'a WlSurface, bool)> {
        let pending = &self.state.pending_callbacks;
        visible
            .normal
            .intersection(pending)
            .map(|s| (s, true))
            .chain(visible.previews.intersection(pending).map(|s| (s, false)))
            .filter(|(s, _)| s.is_alive())
    }

    pub fn callback_pending(&self, surface: &WlSurface) -> bool {
        self.state.pending_callbacks.contains(surface) && surface.is_alive()
    }

    /// One opportunity between captures or on X11 mapping. Neither confirms
    /// an image nor completes presentation feedback.
    pub fn grant_unshown(&mut self, surface: &WlSurface) -> bool {
        if !self.callback_pending(surface) || self.visible_on_output(surface) {
            return false;
        }
        with_current(surface, |current| self.state.grant(surface, current, false));
        true
    }

    /// Previous delivery and image progress for the granted prefix.
    pub fn ready_callback(&self, surface: &WlSurface) -> Option<(Option<Instant>, bool)> {
        let grant = self.state.grants.get(surface)?;
        surface
            .is_alive()
            .then_some((grant.last_done, grant.updated))
    }

    pub fn finish_idle_callbacks(&mut self, surface: &WlSurface) -> Option<Instant> {
        let grant = self.state.grants.remove(surface)?;
        let at: Duration = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .into();
        let sent = Instant::now();
        with_current(surface, |current| {
            current.last_done = Some(sent);
            for callback in current.callbacks.drain(..grant.count) {
                callback.0.done(at.as_millis() as u32);
            }
            if current.callbacks.is_empty() {
                self.state.pending_callbacks.remove(surface);
            }
        });
        Some(sent)
    }

    pub fn queue_flip(&mut self, output: usize) {
        let frames = &mut self.state.outputs[output].frames;
        debug_assert!(
            frames.flipping.is_empty(),
            "output {output} queued another flip before retiring the previous one"
        );
        mem::swap(&mut frames.flipping, &mut frames.submitted);
    }

    pub fn cancel_flip(&mut self, output: usize) {
        let connector = &mut self.state.outputs[output];
        Self::resolve(
            &mut connector.frames.flipping,
            &connector.monitor,
            None,
            Refresh::Unknown,
            0,
            Kind::empty(),
        );
    }

    pub fn finish_flip(&mut self, output: usize, time: Duration, sequence: u32) {
        let connector = &mut self.state.outputs[output];
        let refresh = Refresh::fixed(Self::mode_period(&connector.monitor));
        Self::resolve(
            &mut connector.frames.flipping,
            &connector.monitor,
            Some(time),
            refresh,
            sequence as u64,
            Kind::Vsync | Kind::HwCompletion,
        );
    }

    fn mode_period(monitor: &Output) -> Duration {
        let rate = monitor
            .current_mode()
            .expect("presentation timing requires a current output mode")
            .refresh;
        Duration::from_nanos(1_000_000_000_000 / rate as u64)
    }

    pub fn finish_frame(&mut self, output: usize, time: Option<Duration>) {
        let connector = &mut self.state.outputs[output];
        let frames = &mut connector.frames;
        let capture = frames.virtual_output.take();
        let monitor = capture.as_ref().unwrap_or(&connector.monitor);
        // A headless display has a maximum cadence. A capture has no clock.
        let refresh = if capture.is_none() && time.is_some() {
            Refresh::variable(Self::mode_period(monitor))
        } else {
            Refresh::Unknown
        };
        Self::resolve(
            &mut frames.submitted,
            monitor,
            time,
            refresh,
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
            mut feedback,
        } in batch.drain(..)
        {
            if !surface.is_alive() {
                continue;
            }
            if let Some(time) = time {
                for request in feedback.callbacks.drain(..) {
                    request.presented(monitor, time, refresh, seq, flags);
                }
            } else {
                with_current(&surface, |current| {
                    if current.revision == revision {
                        current.feedback = feedback;
                    }
                });
            }
        }
    }
}
