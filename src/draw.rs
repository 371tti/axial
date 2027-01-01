use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use axial_renderer::{Content, Decoration, DrawItem, FULL_UV, RoundedClip, Transition};
use smithay::{
    desktop::{PopupKind, PopupManager},
    input::pointer::{CursorImageStatus, CursorImageSurfaceData},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
    wayland::{
        compositor::{
            SurfaceAttributes, SurfaceData, TraversalAction, with_states,
            with_surface_tree_downward,
        },
        shell::xdg::SurfaceCachedState,
    },
};

use crate::{
    Layout, LayoutItem, Result,
    desktop::{Cursors, Desktop, DrawnSurface, SnapshotPart, Surface},
};
use axial_core::{
    BezierSample, Camera, Effect, Outline, ShaderId, SurfaceBounds, WindowId, WindowPlacement,
    WindowTransition,
};

/// A visual transition in the source Viewport's pixels, before projection.
#[derive(Clone, Copy)]
pub(super) struct CursorMotion {
    viewport: usize,
    from: [f64; 2],
    to: [f64; 2],
    start: Instant,
}

impl CursorMotion {
    pub fn update(slot: &mut Option<Self>, viewport: usize, to: [f64; 2], now: Instant) {
        let previous = slot.filter(|m| m.viewport == viewport);
        if previous.is_some_and(|m| m.to == to) {
            return;
        }
        *slot = Some(Self {
            viewport,
            from: previous.map_or(to, |m| m.at(now)),
            to,
            start: now,
        });
    }

    pub fn project_point(point: [f64; 2], source: Camera, observer: Camera) -> [f64; 2] {
        let origin = observer.screen_position(source.origin, source.fractional_offset);
        [0, 1].map(|i| origin[i] + point[i] * observer.scale / source.scale)
    }

    pub fn project(
        self,
        now: Instant,
        source: Camera,
        observer: Camera,
        size: [u32; 2],
    ) -> ([f64; 2], bool) {
        let current = Self::project_point(self.at(now), source, observer);
        let end = Self::project_point(self.to, source, observer);
        // An off-screen cursor can enter the view before reaching its target.
        let moving = current != end
            && (0..2).all(|i| {
                current[i].min(end[i]) < f64::from(size[i]) && current[i].max(end[i]) >= 0.
            });
        (current, moving)
    }

    fn at(self, now: Instant) -> [f64; 2] {
        const DURATION: Duration = Duration::from_millis(80);
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= DURATION || self.from == self.to {
            return self.to;
        }
        // Frequent retargeting needs an immediate response, then a gentle stop.
        let t = 1. - (1. - elapsed.div_duration_f64(DURATION)).powi(3);
        [0, 1].map(|i| self.from[i] + (self.to[i] - self.from[i]) * t)
    }
}

pub(super) struct Cursor<'a> {
    pub position: [f64; 2],
    pub image: &'a CursorImageStatus,
    pub sprites: &'a Cursors,
    pub tag: Option<&'a axial_renderer::TextureRef>,
}

// Keep only identities and placement between frames. In particular a snapshot
// must not keep a DMA-BUF lease alive after the GPU releases it.
#[derive(Default)]
pub(super) struct Scene {
    pub composition: axial_renderer::Composition,
    pub debug_damage: bool,
    camera: Option<Camera>,
}

impl Scene {
    // A lock image has no desktop camera and cannot inherit desktop pixels.
    pub fn select_camera(&mut self, camera: Option<Camera>) {
        if camera.is_none() || self.camera != camera {
            self.composition = Default::default();
            self.camera = camera;
        }
    }
}

#[derive(Default)]
pub(super) struct DrawList {
    pub next_frame: bool,
    pub cursor_animation: bool,
    pub items: Vec<DrawItem>,
    // A suffix of the same allocation. None means cursors were not requested.
    pub cursor_start: Option<usize>,
    pub surfaces: axial_wl::FrameSurfaces,
}

impl DrawList {
    pub fn animated(&self) -> bool {
        self.next_frame || self.cursor_animation
    }

    pub fn insert_overlay(&mut self, item: DrawItem) {
        let at = self.cursor_start.unwrap_or(self.items.len());
        self.items.insert(at, item);
        if let Some(start) = &mut self.cursor_start {
            *start += 1;
        }
    }

    fn surface(&mut self, surface: &WlSurface, content: &Surface, rect: [f32; 4]) {
        self.surfaces.normal.insert(surface.clone());
        self.items.push(DrawItem {
            uv: content.uv,
            opaque: content.opaque.clone(),
            ..DrawItem::new(
                rect,
                Content::Texture(content.texture.clone(), content.opacity),
            )
        });
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Hit {
    pub window: Option<WindowId>,
    pub layer: Option<WlSurface>,
    pub surface: WlSurface,
    pub local: [f64; 2],
    pub rect: [f64; 4],
    pub scale: [f64; 2],
}

// Keep all input geometry in f64. Only the final visible draw uses f32.
#[derive(Clone, Copy)]
struct Projection {
    position: [f64; 2],
    scale: [f64; 2],
}

impl Projection {
    fn window([x, y, w, h]: [f64; 4], size: [u32; 2]) -> Result<Self> {
        let scale = [w / f64::from(size[0]), h / f64::from(size[1])];
        if !x.is_finite() || !y.is_finite() || !scale.iter().all(|&v| v.is_finite() && v > 0.) {
            return Err("invalid window projection".into());
        }
        Ok(Self {
            position: [x, y],
            scale,
        })
    }

    fn offset(self, local: [i64; 2]) -> Self {
        let position = [0, 1].map(|i| self.position[i] + local[i] as f64 * self.scale[i]);
        Self { position, ..self }
    }

    fn local(self, pointer: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|i| (pointer[i] - self.position[i]) / self.scale[i])
    }

    /// Keep the candidate list next to the caret, flipping above it when
    /// there is no room below. Do this in the same coordinates as hit tests.
    fn candidate_origin(
        self,
        caret: [i64; 2],
        line_height: i64,
        size: [i64; 2],
        output: [u32; 2],
    ) -> Option<[i64; 2]> {
        let min = self.local([0.; 2]).map(|v| v.ceil() as i64);
        let max = self.local(output.map(f64::from)).map(|v| v.floor() as i64);
        if caret[0] < min[0]
            || caret[0] > max[0]
            || caret[1] + line_height < min[1]
            || caret[1] > max[1]
        {
            return None;
        }
        let last = [0, 1].map(|i| max[i].saturating_sub(size[i]).max(min[i]));
        let below = caret[1] + line_height;
        let y = if below <= last[1] {
            below
        } else {
            caret[1] - size[1]
        };
        Some([caret[0].min(last[0]), y.clamp(min[1], last[1])])
    }

    fn rect(self, size: [f64; 2]) -> [f64; 4] {
        [
            self.position[0],
            self.position[1],
            size[0] * self.scale[0],
            size[1] * self.scale[1],
        ]
    }
}

struct WindowProjection {
    frame: [f64; 4],
    clip: Option<RoundedClip<f64>>,
    end: Projection,
    start: Option<(Projection, BezierSample)>,
    current: Projection,
    effect: Effect,
}

impl WindowProjection {
    fn new(w: &WindowPlacement, camera: Camera, size: [u32; 2], drawing: bool) -> Result<Self> {
        let target = w.target_rect(camera);
        let project = |rect| -> Result<Projection> {
            let mut projection = Projection::window(rect, size)?;
            if !w.scale_to_fit {
                projection.scale = [camera.scale; 2];
            }
            Ok(projection)
        };
        let (frame, start) = if drawing && let Some(t) = w.transition {
            if !t.easing.is_valid() {
                return Err("invalid window easing".into());
            }
            (t.sample(target), Some((project(t.from)?, t.easing)))
        } else {
            (target, None)
        };
        let corners = match (drawing, w.corners.animated) {
            (true, Some(sample)) => sample,
            _ => w.corners.target.map(f32::from),
        };
        let clip = (corners != [0.; 4]).then_some(RoundedClip { frame, corners });
        Ok(Self {
            frame,
            clip,
            end: project(target)?,
            start,
            current: project(frame)?,
            effect: w.effect,
        })
    }

    fn element<'a>(&self, offset: [i64; 2], size: [u32; 2], source: Source<'a>) -> Element<'a> {
        let rect = |p: Projection| p.offset(offset).rect(size.map(f64::from));
        Element {
            crop: None,
            clip: self.clip,
            rect: rect(self.end),
            transition: self.start.map(|(from, easing)| WindowTransition {
                from: rect(from),
                easing,
            }),
            effect: self.effect,
            scale: self.current.scale[0].max(self.current.scale[1]),
            source,
        }
    }
}

/// Fractions of a surface before its buffer transform. The displayed end
/// may exceed the sampled end when a client has not caught up with growth.
#[derive(Clone, Copy)]
struct Crop {
    first: [f64; 2],
    last: [f64; 2],
    end: [f64; 2],
}

struct Element<'a> {
    clip: Option<RoundedClip<f64>>,
    crop: Option<Crop>,
    rect: [f64; 4],
    transition: Option<WindowTransition>,
    effect: Effect,
    scale: f64,
    source: Source<'a>,
}

impl<'a> Element<'a> {
    fn screen(rect: [f64; 4], source: Source<'a>, effect: Effect) -> Self {
        Self {
            rect,
            transition: None,
            effect,
            scale: 1.,
            crop: None,
            clip: None,
            source,
        }
    }

    // Keep the tree rooted at the animated top left. Only a surface touching
    // the old geometry edge can supply pixels for the newly exposed strip.
    fn fit_frame(
        &mut self,
        offset: [i64; 2],
        size: [u32; 2],
        geometry: [u32; 2],
        frame: [f64; 4],
        drawing: bool,
    ) -> bool {
        let mut crop = Crop {
            first: [0.; 2],
            last: [1.; 2],
            end: [1.; 2],
        };
        for i in 0..2 {
            let old = f64::from(geometry[i]);
            if frame[i + 2] == old * self.scale {
                continue;
            }
            let new = frame[i + 2] / self.scale;
            let start = offset[i] as f64;
            let len = f64::from(size[i]);
            let first = start.max(0.);
            let last = (start + len).min(old).min(new);
            if first >= last {
                return false;
            }
            let end = if drawing && start + len >= old {
                new
            } else {
                last
            };
            crop.first[i] = (first - start) / len;
            crop.last[i] = (last - start) / len;
            crop.end[i] = (end - start) / len;
            let fit = |r: &mut [f64; 4]| {
                r[i] += (first - start) * self.scale;
                r[i + 2] = (end - first) * self.scale;
            };
            fit(&mut self.rect);
            if let Some(t) = &mut self.transition {
                fit(&mut t.from);
            }
            self.crop = Some(crop);
        }
        true
    }

    // Opacity and backdrop regions follow the same texels as the surface.
    fn region(&self, mut region: [f32; 4]) -> Option<[f32; 4]> {
        if let Some(crop) = self.crop {
            for i in 0..2 {
                let project = |v: f32| {
                    if v >= crop.last[i] as f32 {
                        1.
                    } else {
                        ((f64::from(v) - crop.first[i]).max(0.) / (crop.end[i] - crop.first[i]))
                            as f32
                    }
                };
                let lo = project(region[i]);
                let hi = project(region[i] + region[i + 2]);
                if lo >= hi {
                    return None;
                }
                region[i] = lo;
                region[i + 2] = hi - lo;
            }
        }
        Some(region)
    }

    fn current_rect(&self) -> [f64; 4] {
        self.transition.map_or(self.rect, |t| t.sample(self.rect))
    }
}

enum Source<'a> {
    Snapshot(&'a SnapshotPart),
    Blur(u16),
    Guide(Decoration),
    Surface(
        &'a WindowPlacement,
        &'a WlSurface,
        &'a Surface,
        Projection,
        &'a SurfaceData,
    ),
    Layer(
        &'a WlSurface,
        &'a WlSurface,
        &'a Surface,
        Projection,
        &'a SurfaceData,
    ),
}

impl Desktop {
    /// Walk front to back. A true return stops at the first hit or error.
    /// A missing ancestor buffer unmaps its entire subsurface branch.
    fn tree(
        &self,
        root: &WlSurface,
        origin: [i64; 2],
        mut visit: impl FnMut(&WlSurface, &Surface, [i64; 2], &SurfaceData) -> bool,
    ) {
        let stopped = Cell::new(false);
        with_surface_tree_downward(
            root,
            origin,
            |surface, data, parent| {
                if stopped.get() {
                    TraversalAction::Break
                } else if self.surfaces.contains_key(surface)
                    && let Some(origin) = surface_origin(data, *parent)
                {
                    TraversalAction::DoChildren(origin)
                } else {
                    TraversalAction::SkipChildren
                }
            },
            |surface, data, parent| {
                if let Some(content) = self.surfaces.get(surface)
                    && let Some(origin) = surface_origin(data, *parent)
                {
                    stopped.set(visit(surface, content, origin, data));
                }
            },
            |_, _, _| !stopped.get(),
        );
    }

    pub(super) fn geometry(&self, root: &WlSurface) -> Option<SurfaceBounds> {
        if !self.mapped(root) {
            return None;
        }
        let mut bounds: Option<SurfaceBounds> = None;
        self.tree(root, [0; 2], |_, content, origin, _| {
            let x0 = origin[0] + i64::from(content.origin[0]);
            let y0 = origin[1] + i64::from(content.origin[1]);
            let rect = SurfaceBounds {
                clipped: false,
                x0,
                y0,
                x1: x0 + i64::from(content.size[0]),
                y1: y0 + i64::from(content.size[1]),
            };
            bounds = Some(if let Some(b) = bounds {
                SurfaceBounds {
                    clipped: false,
                    x0: b.x0.min(x0),
                    y0: b.y0.min(y0),
                    x1: b.x1.max(rect.x1),
                    y1: b.y1.max(rect.y1),
                }
            } else {
                rect
            });
            false
        });
        let bounds = bounds?;
        let geometry = with_states(root, |s| {
            s.cached_state
                .get::<SurfaceCachedState>()
                .current()
                .geometry
        });
        if let Some(g) = geometry {
            let (x, y) = (i64::from(g.loc.x), i64::from(g.loc.y));
            let clipped = SurfaceBounds {
                clipped: false,
                x0: x.max(bounds.x0),
                y0: y.max(bounds.y0),
                x1: (x + i64::from(g.size.w)).min(bounds.x1),
                y1: (y + i64::from(g.size.h)).min(bounds.y1),
            };
            if clipped.x0 < clipped.x1 && clipped.y0 < clipped.y1 {
                return Some(SurfaceBounds {
                    clipped: clipped != bounds,
                    ..clipped
                });
            }
        }
        Some(bounds)
    }

    /// XDG constrains a popup in the parent's window geometry. Use the
    /// requesting camera's input transform, independent of frame scheduling.
    pub fn popup_bounds(
        &self,
        layout: &Layout,
        id: WindowId,
        extent: [u32; 2],
    ) -> Result<Option<Rectangle<i32, Logical>>> {
        let Some(w) = layout.items.iter().find_map(|item| match item {
            LayoutItem::Window(w) if w.window == id => Some(w),
            _ => None,
        }) else {
            return Ok(None);
        };
        let geometry = w.geometry;
        let projection = WindowProjection::new(w, layout.camera, geometry.size(), false)?.current;
        let limit = f64::from(i32::MAX / 8);
        let origin = projection
            .local([0.; 2])
            .map(|n| n.clamp(-limit, limit).round() as i32);
        let size = [0, 1].map(|i| {
            (f64::from(extent[i]) / projection.scale[i])
                .clamp(1., limit)
                .round() as i32
        });
        Ok(Some(Rectangle::new(
            (origin[0], origin[1]).into(),
            (size[0], size[1]).into(),
        )))
    }

    /// Draw and hit-test stream over the same transforms. Input never allocates
    /// draw items, copies input regions or takes GPU references.
    fn elements(
        &self,
        layout: &Layout,
        id: usize,
        extent: [u32; 2],
        drawing: bool,
        mut visit: impl FnMut(Element<'_>) -> Result<bool>,
    ) -> Result<()> {
        let camera = if drawing {
            layout.render_camera
        } else {
            layout.camera
        };
        if !camera.scale.is_finite()
            || camera.scale <= 0.
            || !camera.fractional_offset.iter().all(|n| n.is_finite())
        {
            return Err("invalid camera transform".into());
        }
        if self.layer_elements(id, true, &mut visit)? {
            return Ok(());
        }
        for item in layout.items.iter().rev() {
            match item {
                LayoutItem::Guide {
                    rect,
                    decoration,
                    effect,
                } => {
                    if drawing
                        && visit(Element::screen(*rect, Source::Guide(*decoration), *effect))?
                    {
                        return Ok(());
                    }
                }
                LayoutItem::Snapshot(w, snapshot) => {
                    if !drawing {
                        continue;
                    }
                    let part = WindowProjection::new(w, camera, snapshot.geometry.size(), true)?;
                    for image in snapshot.payload.parts.iter() {
                        if visit(part.element(
                            image.placement.offset,
                            image.size,
                            Source::Snapshot(image),
                        ))? {
                            return Ok(());
                        }
                    }
                }
                LayoutItem::Window(w) => {
                    let window = self.toplevel(w.window)?.wl_surface();
                    if !self.mapped(window) {
                        continue;
                    }
                    let geometry = w.geometry;
                    let size = geometry.size();
                    let part = WindowProjection::new(w, camera, size, drawing)?;
                    let projection = part.current;
                    let mut tree = |root: &WlSurface, origin: [i64; 2]| -> Result<bool> {
                        // Traversal is front to back. Keep menus and IME popups
                        // above the ring, and leave all input geometry intact.
                        if drawing
                            && root == window
                            && let Some(outline) = w.outline
                        {
                            let effect = Effect {
                                shader: outline.shader,
                                ..Effect::default()
                            };
                            for rect in outline.rectangles(
                                part.frame,
                                part.clip
                                    .map_or(0., |c| c.corners.into_iter().fold(0., f32::max)),
                            ) {
                                let mut edge = Element::screen(
                                    rect,
                                    Source::Guide(outline.decoration),
                                    effect,
                                );
                                edge.clip = part.clip;
                                if visit(edge)? {
                                    return Ok(true);
                                }
                            }
                        }
                        let mut result = Ok(false);
                        let mut order = 0;
                        self.tree(root, origin, |surface, content, local, state| {
                            let anchor = projection.offset(local);
                            let offset = [0, 1].map(|i| local[i] + i64::from(content.origin[i]));
                            if drawing && root == window {
                                content.drawn.set(Some(DrawnSurface {
                                    window: w.window,
                                    geometry,
                                    offset,
                                    order,
                                }));
                                order += 1;
                            }
                            let mut element = part.element(
                                offset,
                                content.size,
                                Source::Surface(w, surface, content, anchor, state),
                            );
                            if root != window {
                                // Popups and IME candidates can extend beyond their parent.
                                element.clip = None;
                            } else if !w.scale_to_fit
                                && !element.fit_frame(
                                    offset,
                                    content.size,
                                    size,
                                    part.frame,
                                    drawing,
                                )
                            {
                                if drawing {
                                    return false;
                                }
                                // Preserve an existing grab on a fully clipped child.
                                element.rect[2] = 0.;
                            }
                            result = visit(element);
                            !matches!(result, Ok(false))
                        });
                        result
                    };
                    for (parent, popup, offset) in self.x11_popups.iter().rev() {
                        if parent == window && tree(popup, *offset)? {
                            return Ok(());
                        }
                    }
                    // PopupManager returns the topmost popup first. Its offset is
                    // already relative to the toplevel's window geometry.
                    for (popup, at) in PopupManager::popups_for_surface(window) {
                        let root = popup.wl_surface();
                        let Some(g) = self.geometry(root) else {
                            continue;
                        };
                        let mut pos = [i64::from(at.x), i64::from(at.y)];
                        if let PopupKind::InputMethod(ime) = &popup {
                            let Some(parent) =
                                ime.get_parent().and_then(|p| self.geometry(&p.surface))
                            else {
                                continue;
                            };
                            let cursor = ime.text_input_rectangle();
                            let Some(origin) = projection.candidate_origin(
                                [
                                    pos[0] + i64::from(cursor.loc.x) - parent.x0,
                                    pos[1] + i64::from(cursor.loc.y) - parent.y0,
                                ],
                                i64::from(cursor.size.h.max(0)),
                                [g.x1 - g.x0, g.y1 - g.y0],
                                extent,
                            ) else {
                                continue;
                            };
                            pos = origin;
                        }
                        if tree(root, [pos[0] - g.x0, pos[1] - g.y0])? {
                            return Ok(());
                        }
                    }
                    // Popups above can extend past the parent. Cull the remaining
                    // tree only if the XDG frame encloses every child.
                    if drawing
                        && !geometry.clipped
                        && w.transition.is_none()
                        && w.effect.visual_outset == Some(0.)
                        && outside(part.frame, 0., extent)
                    {
                        continue;
                    }
                    if tree(window, [-geometry.x0, -geometry.y0])? {
                        return Ok(());
                    }
                    // One backdrop behind the entire tree, excluding client shadows.
                    if drawing
                        && self.blur.enabled
                        && let Some(radius) = self.blur.forced_radius(w.window)
                        && visit(Element {
                            clip: part.clip,
                            ..Element::screen(part.frame, Source::Blur(radius), Effect::default())
                        })?
                    {
                        return Ok(());
                    }
                }
            }
        }
        if !self.layer_elements(id, false, &mut visit)?
            && drawing
            && let Some(color) = layout.background
        {
            visit(Element::screen(
                [0., 0., f64::from(extent[0]), f64::from(extent[1])],
                Source::Guide(Decoration::solid(color)),
                Effect::default(),
            ))?;
        }
        Ok(())
    }

    fn layer_elements(
        &self,
        id: usize,
        front: bool,
        visit: &mut impl FnMut(Element<'_>) -> Result<bool>,
    ) -> Result<bool> {
        use smithay::wayland::shell::wlr_layer::Layer;
        for (layer, position) in self.views[&id].layer_placements.iter().rev() {
            if matches!(layer.layer(), Layer::Top | Layer::Overlay) != front {
                continue;
            }
            let projection = Projection {
                position: position.map(f64::from),
                scale: [1.; 2],
            };
            let mut tree = |root: &WlSurface, origin: [i64; 2]| {
                let mut result = Ok(false);
                self.tree(root, origin, |surface, content, local, state| {
                    let anchor = projection.offset(local);
                    result = visit(Element {
                        crop: None,
                        clip: None,
                        rect: anchor
                            .offset(content.origin.map(i64::from))
                            .rect(content.size.map(f64::from)),
                        transition: None,
                        effect: Effect::default(),
                        scale: 1.,
                        source: Source::Layer(layer.wl_surface(), surface, content, anchor, state),
                    });
                    !matches!(result, Ok(false))
                });
                result
            };
            for (popup, at) in PopupManager::popups_for_surface(layer.wl_surface()) {
                let root = popup.wl_surface();
                if let Some(g) = self.geometry(root)
                    && tree(root, [i64::from(at.x) - g.x0, i64::from(at.y) - g.y0])?
                {
                    return Ok(true);
                }
            }
            if tree(layer.wl_surface(), [0; 2])? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Inhibition depends on exposed pixels even when rendering does no occlusion culling.
    pub fn inhibitor_visible(
        &self,
        layout: &Layout,
        id: usize,
        inhibits: impl Fn(&WlSurface) -> bool,
    ) -> Result<bool> {
        use smithay::utils::{Logical, Rectangle};
        let extent = self.views[&id].size;
        let bounds =
            Rectangle::<i32, Logical>::from_size((extent[0] as i32, extent[1] as i32).into());
        let mut covered = Vec::new();
        let mut visible = false;
        self.elements(layout, id, extent, true, |element| {
            let [x, y, w, h] = element.current_rect();
            // Clip before converting to pixels. World positions can be far outside i32.
            let clip = |l: f64, t: f64, r: f64, b: f64| {
                let pixel =
                    |n: f64, limit: u32| (n - 0.5).ceil().clamp(0., f64::from(limit)) as i32;
                let (x0, y0) = (pixel(l, extent[0]), pixel(t, extent[1]));
                let (x1, y1) = (pixel(r, extent[0]), pixel(b, extent[1]));
                Rectangle::<i32, Logical>::new((x0, y0).into(), (x1 - x0, y1 - y0).into())
            };
            let mut area = clip(x, y, x + w, y + h);
            if let Some(mask) = element.clip {
                let [x, y, w, h] = mask.frame;
                let Some(part) = area.intersection(clip(x, y, x + w, y + h)) else {
                    return Ok(false);
                };
                area = part;
            }
            if area.is_empty() {
                return Ok(false);
            }
            match element.source {
                Source::Surface(_, surface, content, _, _)
                | Source::Layer(_, surface, content, _, _) => {
                    if content.opacity == 0. {
                        return Ok(false);
                    }
                    if inhibits(surface) && !area.subtract_rects(covered.iter().copied()).is_empty()
                    {
                        visible = true;
                        return Ok(true);
                    }
                    if content.opacity < 1. || element.effect.shader != ShaderId::DEFAULT {
                        return Ok(false);
                    }
                    // Only count guaranteed opaque pixels. A rounded corner can
                    // expose an inhibitor underneath an otherwise opaque surface.
                    let mut cover = |part: Rectangle<i32, Logical>| {
                        let Some(mask) = element.clip else {
                            covered.push(part);
                            return;
                        };
                        let [x, y, w, h] = mask.frame;
                        let corners = mask
                            .corners
                            .into_iter()
                            .enumerate()
                            .filter(|&(_, radius)| radius > 0.)
                            .map(|(i, radius)| {
                                let r = f64::from(radius).min(w.min(h) / 2.);
                                let l = if i & 1 == 0 { x } else { x + w - r };
                                let t = if i < 2 { y } else { y + h - r };
                                clip(l, t, l + r, t + r)
                            });
                        covered.extend(part.subtract_rects(corners));
                    };
                    if content.texture.is_opaque() {
                        cover(area);
                    } else if let Some(region) = &content.opaque {
                        for [l, t, r, b] in region.iter().filter_map(|&r| element.region(r)) {
                            let part = clip(
                                x + w * f64::from(l),
                                y + h * f64::from(t),
                                x + w * f64::from(l + r),
                                y + h * f64::from(t + b),
                            );
                            if let Some(part) = area.intersection(part) {
                                cover(part);
                            }
                        }
                    }
                }
                Source::Guide(d)
                    if element.clip.is_none()
                        && (d.base[3] == 1. || d.amount == 1.)
                        && (d.accent[3] == 1. || d.amount == 0.)
                        && element.effect.shader == ShaderId::DEFAULT =>
                {
                    covered.push(area)
                }
                _ => {}
            }
            Ok(covered.last() == Some(&bounds))
        })?;
        Ok(visible)
    }

    pub fn hit(&self, layout: &Layout, grab: Option<&WlSurface>) -> Result<Option<Hit>> {
        self.hit_on(layout, grab, None, self.pointer, self.active, 0)
    }

    pub fn hit_on(
        &self,
        layout: &Layout,
        grab: Option<&WlSurface>,
        exclude: Option<WindowId>,
        pointer: [f64; 2],
        id: usize,
        seat: usize,
    ) -> Result<Option<Hit>> {
        let mut hit = None;
        self.elements(layout, id, self.views[&id].size, false, |element| {
            if grab.is_none()
                && (!contains(element.current_rect(), pointer)
                    || element
                        .clip
                        .is_some_and(|clip| !inside_window(clip, pointer)))
            {
                return Ok(false);
            }
            let (window, layer, surface, anchor, state) = match element.source {
                Source::Surface(w, surface, _, anchor, state)
                    if Some(w.window) != exclude && (w.accepts_input || grab.is_some()) =>
                {
                    (Some(w.window), None, surface, anchor, state)
                }
                Source::Layer(root, surface, _, anchor, state)
                    if axial_wl::accepts_layer_input(root, seat) =>
                {
                    (None, Some(root), surface, anchor, state)
                }
                _ => return Ok(false),
            };
            let local = anchor.local(pointer);
            let accepts = if let Some(grab) = grab {
                grab == surface
            } else {
                state
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .input_region
                    .as_ref()
                    .is_none_or(|region| {
                        region.contains((local[0].floor() as i32, local[1].floor() as i32))
                    })
            };
            if accepts {
                hit = Some(Hit {
                    window,
                    layer: layer.cloned(),
                    surface: surface.clone(),
                    rect: element.current_rect(),
                    scale: anchor.scale,
                    local,
                });
            }
            Ok(accepts)
        })?;
        Ok(hit)
    }

    #[cfg(test)]
    pub fn hit_at(
        &self,
        layout: &Layout,
        grab: Option<&WlSurface>,
        pointer: [f64; 2],
    ) -> Result<Option<Hit>> {
        self.hit_on(layout, grab, None, pointer, 0, 0)
    }

    #[cfg(test)]
    pub fn draw(&self, layout: &Layout) -> Result<DrawList> {
        self.draw_viewport(
            layout,
            self.active,
            Some(std::iter::once(Cursor {
                position: self.pointer,
                image: &self.cursor,
                sprites: &self.local_cursors,
                tag: None,
            })),
            |_| (layout.render_camera, false),
        )
    }

    // A separate allow-list over the renderer's opaque clear. No normal
    // surfaces, effects, client-supplied cursors, previews or overlays.
    pub fn draw_lock(
        &self,
        root: Option<WlSurface>,
        pointers: impl Iterator<Item = [f64; 2]>,
    ) -> DrawList {
        let mut list = DrawList::default();
        let Some(root) = root else { return list };
        let Some(content) = self.surfaces.get(&root) else {
            return list;
        };
        let [w, h] = content.size;
        list.surfaces.normal.insert(root);
        list.items.push(DrawItem {
            uv: content.uv,
            ..DrawItem::new(
                [0., 0., w as f32, h as f32],
                Content::Texture(content.texture.clone(), 1.),
            )
        });
        for pointer in pointers {
            list.items.push(
                self.local_cursors
                    .item(smithay::input::pointer::CursorIcon::Default, pointer),
            );
        }
        list
    }

    fn cursor_items(
        &self,
        list: &mut DrawList,
        cursor: &Cursor<'_>,
        pointer: [f64; 2],
        extent: Option<[u32; 2]>,
    ) -> Result<()> {
        match cursor.image {
            CursorImageStatus::Hidden => return Ok(()),
            CursorImageStatus::Named(icon) => list.items.push(cursor.sprites.item(*icon, pointer)),
            CursorImageStatus::Surface(root) => {
                let hotspot = with_states(root, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .expect(
                            "Surface cursor drawing requires hotspot data from the pointer role",
                        )
                        .lock()
                        .expect("Cursor role lock poisoned while reading the pointer hotspot")
                        .hotspot
                });
                let mut result = Ok(());
                self.tree(
                    root,
                    [-i64::from(hotspot.x), -i64::from(hotspot.y)],
                    |surface, content, local, _| {
                        let rect = Projection {
                            position: pointer,
                            scale: [1.; 2],
                        }
                        .offset(local)
                        .rect(content.size.map(f64::from));
                        let Some(extent) = extent else {
                            list.surface(surface, content, rect.map(|p| p as f32));
                            return false;
                        };
                        match visible_rect(rect, 1., Effect::default(), extent) {
                            Ok(Some(rect)) => {
                                list.surface(surface, content, rect);
                            }
                            Ok(None) => {}
                            Err(e) => result = Err(e),
                        }
                        result.is_err()
                    },
                );
                result?;
            }
        }
        Ok(())
    }

    // Keep the complete sprite, including the part beyond the capture boundary.
    // Normalizing to image coordinates makes motion independent of texture damage.
    pub fn cursor_image(
        &self,
        cursor: Cursor<'_>,
        extent: [u32; 2],
    ) -> Result<Option<(axial_wl::CursorImage, DrawList)>> {
        let position = cursor.position.map(|p| p.floor() as i32);
        let mut list = DrawList::default();
        self.cursor_items(&mut list, &cursor, [0.; 2], None)?;
        if list.items.is_empty() {
            return Ok(None);
        }
        let mut min = [i64::MAX; 2];
        let mut max = [i64::MIN; 2];
        for item in &list.items {
            for i in 0..2 {
                let origin = i64::from(i32::try_from(item.rect[i] as i64)?);
                min[i] = min[i].min(origin);
                max[i] = max[i].max(origin + item.rect[i + 2] as i64);
            }
        }
        if (0..2).any(|i| {
            max[i] + i64::from(position[i]) <= 0
                || min[i] + i64::from(position[i]) >= i64::from(extent[i])
        }) {
            return Ok(None);
        }
        let size = [
            u32::try_from(max[0] - min[0])?,
            u32::try_from(max[1] - min[1])?,
        ];
        let hotspot = [i32::try_from(-min[0])?, i32::try_from(-min[1])?];
        for item in &mut list.items {
            item.rect[0] += hotspot[0] as f32;
            item.rect[1] += hotspot[1] as f32;
        }
        list.items.reverse();
        Ok(Some((
            axial_wl::CursorImage {
                position,
                hotspot,
                size,
            },
            list,
        )))
    }

    pub fn window_pointer(&self, id: WindowId, hit: &Hit) -> Option<([f64; 2], [u32; 2])> {
        if hit.window != Some(id) {
            return None;
        }
        let root = self.windows().get(&id)?.wl_surface();
        let g = self.geometry(root)?;
        let mut result = None;
        self.tree(root, [-g.x0, -g.y0], |surface, _, local, _| {
            if *surface != hit.surface {
                return false;
            }
            result = Some(([0, 1].map(|i| local[i] as f64 + hit.local[i]), g.size()));
            true
        });
        result
    }

    fn draw_cursors<'a>(
        &self,
        list: &mut DrawList,
        extent: [u32; 2],
        cursors: impl Iterator<Item = Cursor<'a>>,
    ) -> Result<()> {
        let first = list.items.len();
        list.cursor_start = Some(first);
        let mut tags = Vec::new();
        for cursor in cursors {
            let start = list.items.len();
            let pointer = cursor.position.map(f64::floor);
            self.cursor_items(list, &cursor, pointer, Some(extent))?;
            if list.items.len() > start
                && let Some(texture) = cursor.tag
                && let Some(item) = cursor.sprites.tag(texture, pointer, extent, &tags)
            {
                tags.push(item);
            }
        }
        list.items.extend(tags);
        list.items[first..].reverse();
        Ok(())
    }

    // Capture the mapped surface tree in window-local coordinates. Never sample
    // the desktop behind it, even when the surface has alpha or requests blur.
    pub fn draw_window(&self, id: WindowId, hit: Option<Hit>) -> Result<(DrawList, [u32; 2])> {
        let root = self.toplevel(id)?.wl_surface();
        let g = self.geometry(root).ok_or("unmapped capture target")?;
        let mut list = DrawList::default();
        let mut cursor = None;
        self.tree(root, [-g.x0, -g.y0], |surface, content, local, _| {
            let p = Projection {
                position: local.map(|v| v as f64),
                scale: [1.; 2],
            };
            let rect = p
                .offset(content.origin.map(i64::from))
                .rect(content.size.map(f64::from));
            if outside(rect, 0., g.size()) {
                return false;
            }
            if let Some(hit) = &hit
                && hit.surface == *surface
            {
                cursor = Some(Cursor {
                    position: [0, 1].map(|i| p.position[i] + hit.local[i]),
                    image: &self.cursor,
                    sprites: &self.local_cursors,
                    tag: None,
                });
            }
            list.surface(surface, content, rect.map(|v| v as f32));
            false
        });
        list.items.reverse();
        if hit.is_some() {
            self.draw_cursors(&mut list, g.size(), cursor.into_iter())?;
        }
        Ok((list, g.size()))
    }

    pub fn draw_viewport<'a>(
        &self,
        layout: &Layout,
        id: usize,
        cursors: Option<impl Iterator<Item = Cursor<'a>>>,
        camera_for: impl Fn(usize) -> (Camera, bool),
    ) -> Result<DrawList> {
        let extent = self.views[&id].size;
        let mut list = DrawList::default();
        if layout.overview {
            self.overview(
                &mut list,
                id,
                layout.render_camera,
                extent,
                camera_for,
                layout.overview_border,
            )?;
        }
        let limit_previews = self.thumbnail_fps.is_some() && layout.overview;
        self.elements(layout, id, extent, true, |element| {
            let Some(current) = visible_rect(
                element.current_rect(),
                element.scale,
                element.effect,
                extent,
            )?
            else {
                return Ok(false);
            };
            let preview = match &element.source {
                Source::Surface(window, ..) if limit_previews => {
                    let [x, y, w, h] = window.target_rect(layout.normal);
                    x + w <= 0. || y + h <= 0. || x >= extent[0] as f64 || y >= extent[1] as f64
                }
                _ => false,
            };
            let (rect, transition) = if let Some(t) = element.transition {
                let (from, to) = render_rect(t.from)
                    .zip(render_rect(element.rect))
                    .unwrap_or((current, current));
                (
                    to,
                    Some(Transition {
                        from,
                        easing: t.easing,
                    }),
                )
            } else {
                (current, None)
            };
            let mut blur = &[][..];
            let mut opaque = None;
            let (content, uv) = match element.source {
                Source::Blur(radius) => (Content::Blur([current].into(), radius), FULL_UV),
                Source::Guide(d) => {
                    list.next_frame |= d.progress < 1.;
                    (Content::Decoration(d), FULL_UV)
                }
                Source::Snapshot(image) => (
                    Content::Texture(image.texture.clone(), image.opacity),
                    image.uv,
                ),
                Source::Surface(_, surface, content, _, _)
                | Source::Layer(_, surface, content, _, _) => {
                    if preview {
                        list.surfaces.previews.insert(surface.clone());
                    } else {
                        list.surfaces.normal.insert(surface.clone());
                    }
                    opaque = content.opaque.as_ref().map(|regions| {
                        if element.crop.is_none() {
                            regions.clone()
                        } else {
                            regions.iter().filter_map(|&r| element.region(r)).collect()
                        }
                    });
                    if self.blur.enabled && !content.blur.is_empty()
                        && !matches!(element.source, Source::Surface(w, ..) if self.blur.windows.contains_key(&w.window))
                    {
                        blur = &content.blur;
                    }
                    (
                        Content::Texture(content.texture.clone(), content.opacity),
                        content.uv,
                    )
                }
            };
            let clip = element.clip.map(|c| RoundedClip {
                frame: c.frame.map(|n| n as f32),
                corners: c.corners,
            });
            let mut item = DrawItem {
                opaque,
                clip,
                rect,
                transition,
                uv,
                content,
                shader: element.effect.shader,
                parameters: element.effect.parameters,
            };
            if let Some(crop) = element.crop {
                item.crop(crop.first, crop.last, crop.end);
            }
            list.items.push(item);
            // The list is built front to back. Snapshot just before drawing the surface.
            if blur.is_empty() {
                return Ok(false);
            }
            let [x, y, w, h] = current;
            let regions: std::rc::Rc<[_]> = blur
                .iter()
                .filter_map(|&region| element.region(region))
                .map(|[l, t, r, b]| [x + l * w, y + t * h, r * w, b * h])
                .collect();
            if !regions.is_empty() {
                list.items.push(DrawItem {
                    clip,
                    ..DrawItem::new(current, Content::Blur(regions, self.blur.radius))
                });
            }
            Ok(false)
        })?;
        list.items.reverse();
        if let Some(cursors) = cursors {
            self.draw_cursors(&mut list, extent, cursors)?;
        }
        Ok(list)
    }
}

fn surface_origin(data: &SurfaceData, parent: [i64; 2]) -> Option<[i64; 2]> {
    let [x, y] = axial_wl::surface_position(data)?;
    // Each link contributes one i32 offset, and tree size is bounded.
    Some([parent[0] + i64::from(x), parent[1] + i64::from(y)])
}

fn contains([x, y, w, h]: [f64; 4], [px, py]: [f64; 2]) -> bool {
    x <= px && px < x + w && y <= py && py < y + h
}

// Input follows the destination frame, even while the display interpolates.
fn inside_window(clip: RoundedClip<f64>, pointer: [f64; 2]) -> bool {
    if !contains(clip.frame, pointer) {
        return false;
    }
    let [x, y, w, h] = clip.frame;
    let [px, py] = [pointer[0] - x, pointer[1] - y];
    let corner = usize::from(px >= w / 2.) + 2 * usize::from(py >= h / 2.);
    let r = f64::from(clip.corners[corner]).min(w.min(h) / 2.);
    let dx = (r - px.min(w - px)).max(0.);
    let dy = (r - py.min(h - py)).max(0.);
    dx * dx + dy * dy <= r * r
}

fn outside([x, y, w, h]: [f64; 4], pad: f64, viewport: [u32; 2]) -> bool {
    x + w + pad <= 0.
        || y + h + pad <= 0.
        || x - pad >= f64::from(viewport[0])
        || y - pad >= f64::from(viewport[1])
}

fn visible_rect(
    rect: [f64; 4],
    scale: f64,
    effect: Effect,
    viewport: [u32; 2],
) -> Result<Option<[f32; 4]>> {
    let [x, y, w, h] = rect;
    let bounds = [x, y, w, h, x + w, y + h];
    if !bounds.iter().all(|n| n.is_finite()) || w <= 0. || h <= 0. {
        return Err("invalid projected rectangle".into());
    }
    if let Some(outset) = effect.visual_outset {
        let pad = outset * scale;
        if !pad.is_finite() || pad < 0. {
            return Err("invalid visual bounds".into());
        }
        if outside(rect, pad, viewport) {
            return Ok(None);
        }
    }
    let rect =
        render_rect(rect).ok_or("visible rectangle exceeds supported coordinate precision")?;
    Ok(Some(rect))
}

fn render_rect([x, y, w, h]: [f64; 4]) -> Option<[f32; 4]> {
    // Leave at least one significant fractional bit in the f32 vertex coordinates.
    [x, y, w, h, x + w, y + h]
        .iter()
        .all(|v| v.abs() < 8_388_608.)
        .then(|| [x, y, w, h].map(|v| v as f32))
}

impl Desktop {
    fn overview(
        &self,
        list: &mut DrawList,
        current: usize,
        camera: Camera,
        extent: [u32; 2],
        camera_for: impl Fn(usize) -> (Camera, bool),
        border: Outline,
    ) -> Result<()> {
        let mut labels = Vec::new();
        for (&id, view) in &self.views {
            if id == current {
                continue;
            }
            let (source, moving) = camera_for(id);
            list.next_frame |= moving;
            let [x, y, w, h] = camera.viewport_rect(source, view.size);
            if x + w <= 0. || y + h <= 0. || x >= extent[0] as f64 || y >= extent[1] as f64 {
                continue;
            }
            let frame = [x, y, w, h];
            let mut decoration = border.decoration;
            for (channel, color) in decoration.accent.iter_mut().zip(view.style.color) {
                *channel *= color;
            }
            for edge in border.rectangles(frame, 0.) {
                if let Some(rect) = visible_rect(edge, 1., Effect::default(), extent)? {
                    list.items.push(DrawItem {
                        shader: border.shader,
                        ..DrawItem::new(rect, Content::Decoration(decoration))
                    });
                }
            }
            if let Some(tab) = view.style.tab(frame, extent, &labels, decoration.amount) {
                labels.push(tab);
            }
        }
        // The list is built front to back. Keep all labels above all outlines.
        list.items.splice(..0, labels);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_cursor_retargets_continuously_before_projection_and_resets_on_transfer() {
        let start = Instant::now();
        let mut motion = None;
        let source = Camera {
            origin: [12, -8],
            scale: 2.,
            ..Camera::default()
        };
        let observer = Camera {
            origin: [-4, 0],
            scale: 0.5,
            ..Camera::default()
        };
        let project = |motion: Option<CursorMotion>, ms| {
            motion.expect("sampled pointer").project(
                start + Duration::from_millis(ms),
                source,
                observer,
                [96, 64],
            )
        };
        CursorMotion::update(&mut motion, 1, [8., 16.], start);
        CursorMotion::update(&mut motion, 1, [88., 48.], start);
        let halfway = project(motion, 40);
        assert_eq!(halfway, ([27.5, 15.], true));
        let middle = start + Duration::from_millis(40);
        CursorMotion::update(&mut motion, 1, [56., 24.], middle);
        assert_eq!(project(motion, 40), halfway);
        assert_eq!(project(motion, 120), ([22., 10.], false));
        CursorMotion::update(&mut motion, 2, [32., 16.], middle);
        assert_eq!(project(motion, 40), ([16., 8.], false));
    }
}
