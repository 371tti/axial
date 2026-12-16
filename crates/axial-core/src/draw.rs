use std::{
    cell::Cell,
    collections::HashSet,
    rc::{Rc, Weak},
};

use axial_renderer::{Content, DrawItem, Transition};
use smithay::{
    desktop::{PopupKind, PopupManager},
    input::pointer::{CursorImageStatus, CursorImageSurfaceData},
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    wayland::{
        compositor::{
            SurfaceAttributes, SurfaceData, TraversalAction, with_states,
            with_surface_tree_downward,
        },
        shell::xdg::SurfaceCachedState,
    },
};

use crate::{
    Effect, Layout, LayoutItem, Rect, Result, WindowId, WindowPlacement, WindowTransition,
    desktop::{Desktop, Surface},
};

pub(super) type CursorLabel = (axial_renderer::TextureRef, u32, u32);

pub(super) struct Cursor<'a> {
    pub position: [f64; 2],
    pub image: &'a CursorImageStatus,
    pub label: Option<&'a CursorLabel>,
}

// Keep only identities and placement between frames. In particular a snapshot
// must not keep a DMA-BUF lease alive after the GPU releases it.
#[derive(Default)]
pub(super) struct Scene {
    pub cursorless: bool,
    items: Vec<Placement>,
    pub normal: HashSet<WlSurface>,
    pub previews: HashSet<WlSurface>,
}

struct Placement {
    rect: [f32; 4],
    transition: Option<Transition>,
    shader: axial_renderer::ShaderId,
    parameters: [f32; 4],
    content: Material,
}

enum Material {
    Solid([f32; 4]),
    Texture(Weak<axial_renderer::Texture>),
    Blur,
}

impl Placement {
    fn matches(&self, item: &DrawItem) -> bool {
        self.rect == item.rect
            && self.transition == item.transition
            && self.shader == item.shader
            && self.parameters == item.parameters
            && match (&self.content, &item.content) {
                (Material::Solid(a), Content::Solid(b)) => a == b,
                (Material::Texture(old), Content::Texture(t, _)) => old.as_ptr() == Rc::as_ptr(t),
                (Material::Blur, Content::Blur(_)) => true,
                _ => false,
            }
    }
}

impl Scene {
    pub fn affected(&self, changed: &HashSet<WlSurface>) -> bool {
        !self.normal.is_disjoint(changed) || !self.previews.is_disjoint(changed)
    }

    // UV, opacity and blur regions only change on a Surface commit, handled by affected().
    pub fn matches(&self, list: &DrawList) -> bool {
        self.items.len() == list.items.len()
            && self
                .items
                .iter()
                .zip(&list.items)
                .all(|(a, b)| a.matches(b))
            && self.normal == list.visible
            && self.previews == list.previews
    }

    pub fn remember(&mut self, list: &DrawList) {
        self.normal.clone_from(&list.visible);
        self.previews.clone_from(&list.previews);
        self.items.clear();
        self.items.extend(list.items.iter().map(|item| Placement {
            rect: item.rect,
            transition: item.transition,
            shader: item.shader,
            parameters: item.parameters,
            content: match &item.content {
                Content::Solid(c) => Material::Solid(*c),
                Content::Texture(t, _) => Material::Texture(Rc::downgrade(t)),
                Content::Blur(_) => Material::Blur,
            },
        }));
    }
}

#[derive(Default)]
pub(super) struct DrawList {
    pub items: Vec<DrawItem>,
    pub visible: HashSet<WlSurface>,
    pub previews: HashSet<WlSurface>,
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

struct Element<'a> {
    rect: [f64; 4],
    transition: Option<WindowTransition>,
    effect: Effect,
    scale: f64,
    source: Source<'a>,
}

impl Element<'_> {
    fn current_rect(&self) -> [f64; 4] {
        self.transition.map_or(self.rect, |t| t.sample(self.rect))
    }
}

enum Source<'a> {
    Solid([f32; 4]),
    Guide([f32; 4]),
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

    pub(super) fn geometry(&self, root: &WlSurface) -> Option<Rect> {
        if !root.is_alive() || !self.surfaces.contains_key(root) {
            return None;
        }
        let mut bounds: Option<Rect> = None;
        self.tree(root, [0; 2], |_, content, origin, _| {
            let x0 = origin[0] + i64::from(content.origin[0]);
            let y0 = origin[1] + i64::from(content.origin[1]);
            let rect = Rect {
                x0,
                y0,
                x1: x0 + i64::from(content.size[0]),
                y1: y0 + i64::from(content.size[1]),
            };
            bounds = Some(if let Some(b) = bounds {
                Rect {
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
            let clipped = Rect {
                x0: x.max(bounds.x0),
                y0: y.max(bounds.y0),
                x1: (x + i64::from(g.size.w)).min(bounds.x1),
                y1: (y + i64::from(g.size.h)).min(bounds.y1),
            };
            if clipped.x0 < clipped.x1 && clipped.y0 < clipped.y1 {
                return Some(clipped);
            }
        }
        Some(bounds)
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
                    color,
                    effect,
                } => {
                    if visit(Element {
                        rect: *rect,
                        transition: None,
                        effect: *effect,
                        scale: 1.,
                        source: Source::Guide(*color),
                    })? {
                        return Ok(());
                    }
                }
                LayoutItem::Rectangle(r) => {
                    let Rect { x0, y0, x1, y1 } = r.rect;
                    let w = x1
                        .checked_sub(x0)
                        .filter(|v| *v > 0)
                        .ok_or("invalid rectangle width")?;
                    let h = y1
                        .checked_sub(y0)
                        .filter(|v| *v > 0)
                        .ok_or("invalid rectangle height")?;
                    let projection = Projection {
                        position: camera.screen_position([x0, y1], [0.; 2]),
                        scale: [camera.scale; 2],
                    };
                    if visit(Element {
                        rect: projection.rect([w as f64, h as f64]),
                        transition: None,
                        effect: r.effect,
                        scale: camera.scale,
                        source: Source::Solid(r.color),
                    })? {
                        return Ok(());
                    }
                }
                LayoutItem::Window(w) => {
                    let window = self.toplevel(w.window)?.wl_surface();
                    let Some(geometry) = self.geometry(window) else {
                        continue;
                    };
                    let size = geometry.size();
                    let target = w.target_rect(camera);
                    let end = Projection::window(target, size)?;
                    let (projection, start) = if drawing && let Some(t) = w.transition {
                        if !t.easing.is_valid() {
                            return Err("invalid window easing".into());
                        }
                        (
                            Projection::window(t.sample(target), size)?,
                            Some((Projection::window(t.from, size)?, t.easing)),
                        )
                    } else {
                        (end, None)
                    };
                    if drawing && id == self.active {
                        // Keep popup constraints inside Smithay's i32 arithmetic range.
                        let limit = f64::from(i32::MAX / 8);
                        let origin = projection
                            .local([0.; 2])
                            .map(|n| n.clamp(-limit, limit).round() as i32);
                        let size = [0, 1].map(|i| {
                            (f64::from(extent[i]) / projection.scale[i])
                                .clamp(1., limit)
                                .round() as i32
                        });
                        axial_wl::WaylandControl::set_popup_bounds(window, origin, size);
                    }
                    let mut tree = |root: &WlSurface, origin: [i64; 2]| -> Result<bool> {
                        let mut result = Ok(false);
                        self.tree(root, origin, |surface, content, local, state| {
                            let anchor = projection.offset(local);
                            let surface_rect = |p: Projection| {
                                p.offset(local)
                                    .offset(content.origin.map(i64::from))
                                    .rect(content.size.map(f64::from))
                            };
                            result = visit(Element {
                                rect: surface_rect(end),
                                transition: start.map(|(from, easing)| WindowTransition {
                                    from: surface_rect(from),
                                    easing,
                                }),
                                effect: w.effect,
                                scale: projection.scale[0].max(projection.scale[1]),
                                source: Source::Surface(w, surface, content, anchor, state),
                            });
                            !matches!(result, Ok(false))
                        });
                        result
                    };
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
                    if tree(window, [-geometry.x0, -geometry.y0])? {
                        return Ok(());
                    }
                }
            }
        }
        self.layer_elements(id, false, &mut visit)?;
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
            let area = clip(x, y, x + w, y + h);
            if area.is_empty() {
                return Ok(false);
            }
            match element.source {
                Source::Surface(_, surface, content, anchor, state)
                | Source::Layer(_, surface, content, anchor, state) => {
                    if content.opacity == 0. {
                        return Ok(false);
                    }
                    if inhibits(surface) && !area.subtract_rects(covered.iter().copied()).is_empty()
                    {
                        visible = true;
                        return Ok(true);
                    }
                    if content.opacity < 1.
                        || element.effect.shader != axial_renderer::ShaderId::DEFAULT
                    {
                        return Ok(false);
                    }
                    if content.texture.is_opaque() {
                        covered.push(area);
                    } else if let Some(region) = &state
                        .cached_state
                        .get::<SurfaceAttributes>()
                        .current()
                        .opaque_region
                    {
                        let [left, top] = anchor.position;
                        for [l, t, r, b] in normalized_region(region, content.size) {
                            let part = clip(
                                left + w * f64::from(l),
                                top + h * f64::from(t),
                                left + w * f64::from(l + r),
                                top + h * f64::from(t + b),
                            );
                            if let Some(part) = area.intersection(part) {
                                covered.push(part);
                            }
                        }
                    }
                }
                Source::Solid(color) | Source::Guide(color)
                    if color[3] == 1.
                        && element.effect.shader == axial_renderer::ShaderId::DEFAULT =>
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
        self.hit_on(layout, grab, self.pointer, self.active)
    }

    pub fn hit_on(
        &self,
        layout: &Layout,
        grab: Option<&WlSurface>,
        pointer: [f64; 2],
        id: usize,
    ) -> Result<Option<Hit>> {
        let mut hit = None;
        self.elements(layout, id, self.views[&id].size, false, |element| {
            if grab.is_none() && !contains(element.current_rect(), pointer) {
                return Ok(false);
            }
            let (window, layer, surface, anchor, state) = match element.source {
                Source::Solid(_) => return Ok(grab.is_none()),
                Source::Surface(w, surface, _, anchor, state)
                    if w.accepts_input || grab.is_some() =>
                {
                    (Some(w.window), None, surface, anchor, state)
                }
                Source::Layer(root, surface, _, anchor, state) => {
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
        self.hit_on(layout, grab, pointer, 0)
    }

    #[cfg(test)]
    pub fn draw(&self, layout: &Layout) -> Result<DrawList> {
        self.draw_viewport(
            layout,
            self.active,
            std::iter::once(Cursor {
                position: self.pointer,
                image: &self.cursor,
                label: None,
            }),
            |_| layout.camera,
        )
    }

    // A separate allow-list over the renderer's opaque clear. No normal
    // surfaces, effects, client-supplied cursors, previews or overlays.
    pub fn draw_lock(&self, output: usize, root: Option<WlSurface>) -> DrawList {
        let mut list = DrawList::default();
        let Some(root) = root else { return list };
        let Some(content) = self.surfaces.get(&root) else {
            return list;
        };
        let [w, h] = content.size;
        list.visible.insert(root);
        let mut draw = |rect, uv, texture| {
            list.items.push(DrawItem {
                rect,
                uv,
                content: Content::Texture(texture, 1.),
                transition: None,
                shader: axial_renderer::ShaderId::DEFAULT,
                parameters: [0.; 4],
            });
        };
        draw(
            [0., 0., w as f32, h as f32],
            content.uv,
            content.texture.clone(),
        );
        if self.active_output() == output {
            let [x, y] = self.pointer;
            draw([x as f32, y as f32, 14., 22.], FULL_UV, self.arrow.clone());
        }
        list
    }

    fn draw_cursors<'a>(
        &self,
        list: &mut DrawList,
        extent: [u32; 2],
        cursors: impl Iterator<Item = Cursor<'a>>,
    ) -> Result<()> {
        let effect = Effect::default();
        let mut labels: Vec<[f32; 3]> = Vec::new();
        for cursor in cursors {
            let pointer = cursor.position.map(f64::floor);
            let before = list.items.len();
            match cursor.image {
                CursorImageStatus::Hidden => continue,
                CursorImageStatus::Named(icon) => {
                    let (texture, [w, h], [x, y]) = self
                        .cursors
                        .get(icon)
                        .and_then(Option::as_ref)
                        .map(|c| (&c.texture, c.size, c.hotspot))
                        .unwrap_or((&self.arrow, [14, 22], [0, 0]));
                    list.items.push(DrawItem {
                        rect: [
                            pointer[0] as f32 - x as f32,
                            pointer[1] as f32 - y as f32,
                            w as f32,
                            h as f32,
                        ],
                        transition: None,
                        uv: FULL_UV,
                        content: Content::Texture(texture.clone(), 1.),
                        shader: effect.shader,
                        parameters: effect.parameters,
                    })
                }
                CursorImageStatus::Surface(root) => {
                    let hotspot = with_states(root, |states| {
                        states
                            .data_map
                            .get::<CursorImageSurfaceData>()
                            .unwrap()
                            .lock()
                            .unwrap()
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
                            match visible_rect(rect, 1., effect, extent) {
                                Ok(Some(rect)) => {
                                    list.visible.insert(surface.clone());
                                    list.items.push(DrawItem {
                                        rect,
                                        transition: None,
                                        uv: content.uv,
                                        content: Content::Texture(
                                            content.texture.clone(),
                                            content.opacity,
                                        ),
                                        shader: effect.shader,
                                        parameters: effect.parameters,
                                    });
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
            if list.items.len() > before
                && let Some((texture, width, height)) = cursor.label
            {
                let [w, h] = [*width as f32, *height as f32];
                let [x, y] = pointer.map(|v| v as f32);
                let left = if x + 16. + w <= extent[0] as f32 {
                    x + 16.
                } else {
                    (x - w - 4.).max(0.)
                };
                // Try rows on both sides when several seats share a hotspot.
                let bottom = (extent[1] as f32 - h).max(0.);
                let first = (y + 14.).min(bottom);
                let top = (0..=labels.len() * 2)
                    .map(|i| {
                        let offset = i.div_ceil(2) as f32 * (h + 2.);
                        if i % 2 == 0 {
                            first + offset
                        } else {
                            first - offset
                        }
                    })
                    .find(|&t| {
                        (0.0..=bottom).contains(&t)
                            && !labels.iter().any(|&[a, b, c]| {
                                left < a + c && left + w > a && t < b + h && t + h > b
                            })
                    })
                    .unwrap_or(first);
                labels.push([left, top, w]);
                list.items.push(DrawItem {
                    rect: [left, top, w, h],
                    transition: None,
                    uv: FULL_UV,
                    content: Content::Texture(texture.clone(), 1.),
                    shader: effect.shader,
                    parameters: effect.parameters,
                });
            }
        }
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
            if rect[0] + rect[2] <= 0.
                || rect[1] + rect[3] <= 0.
                || rect[0] >= g.size()[0] as f64
                || rect[1] >= g.size()[1] as f64
            {
                return false;
            }
            if let Some(hit) = &hit
                && hit.surface == *surface
            {
                cursor = Some(Cursor {
                    position: [0, 1].map(|i| p.position[i] + hit.local[i]),
                    image: &self.cursor,
                    label: None,
                });
            }
            list.visible.insert(surface.clone());
            list.items.push(DrawItem {
                rect: rect.map(|v| v as f32),
                transition: None,
                uv: content.uv,
                content: Content::Texture(content.texture.clone(), content.opacity),
                shader: axial_renderer::ShaderId::DEFAULT,
                parameters: [0.; 4],
            });
            false
        });
        list.items.reverse();
        let n = list.items.len();
        self.draw_cursors(&mut list, g.size(), cursor.into_iter())?;
        list.items[n..].reverse();
        Ok((list, g.size()))
    }

    pub fn draw_viewport<'a>(
        &self,
        layout: &Layout,
        id: usize,
        cursors: impl Iterator<Item = Cursor<'a>>,
        camera_for: impl Fn(usize) -> crate::Camera,
    ) -> Result<DrawList> {
        let extent = self.views[&id].size;
        let mut list = DrawList::default();
        self.draw_cursors(&mut list, extent, cursors)?;
        if let Some(camera) = layout.overview {
            if self.thumbnail_fps.is_some() {
                self.thumbnails(&mut list, layout, id, camera, extent, &camera_for)?;
            }
            self.overview(&mut list, id, camera, extent, &camera_for)?;
        }
        let mut thumbnails = HashSet::new();
        if self.thumbnail_fps.is_some() && layout.overview.is_some() {
            for item in &layout.items {
                let LayoutItem::Window(w) = item else {
                    continue;
                };
                let [x, y, width, height] = w.target_rect(layout.normal);
                if x + width <= 0.
                    || y + height <= 0.
                    || x >= extent[0] as f64
                    || y >= extent[1] as f64
                {
                    thumbnails.insert(w.window);
                }
            }
        }
        self.elements(layout, id, extent, true, |element| {
            let preview =
                matches!(&element.source,Source::Surface(w,..) if thumbnails.contains(&w.window));
            let Some(current) = visible_rect(
                element.current_rect(),
                element.scale,
                element.effect,
                extent,
            )?
            else {
                return Ok(false);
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
            let (content, uv) = match element.source {
                Source::Solid(color) | Source::Guide(color) => (Content::Solid(color), FULL_UV),
                Source::Surface(_, surface, content, _, _)
                | Source::Layer(_, surface, content, _, _) => {
                    if preview {
                        list.previews.insert(surface.clone());
                    } else {
                        list.visible.insert(surface.clone());
                    }
                    blur = &content.blur;
                    (
                        Content::Texture(content.texture.clone(), content.opacity),
                        content.uv,
                    )
                }
            };
            list.items.push(DrawItem {
                rect,
                transition,
                uv,
                content,
                shader: element.effect.shader,
                parameters: element.effect.parameters,
            });
            // The list is built front to back. Snapshot just before drawing the surface.
            if !blur.is_empty() {
                let [x, y, w, h] = current;
                let regions = blur
                    .iter()
                    .map(|[l, t, r, b]| [x + l * w, y + t * h, r * w, b * h])
                    .collect();
                list.items.push(DrawItem {
                    rect: current,
                    transition: None,
                    uv: FULL_UV,
                    content: Content::Blur(regions),
                    shader: axial_renderer::ShaderId::DEFAULT,
                    parameters: [0.; 4],
                });
            }
            Ok(false)
        })?;
        list.items.reverse();
        Ok(list)
    }
}

// Normalize once per commit. Bound the work for adversarial, highly fragmented regions.
pub(super) fn normalized_region(
    region: &smithay::wayland::compositor::RegionAttributes,
    size: [u32; 2],
) -> Vec<[f32; 4]> {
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

fn surface_origin(data: &SurfaceData, parent: [i64; 2]) -> Option<[i64; 2]> {
    let [x, y] = axial_wl::surface_position(data)?;
    // Each link contributes one i32 offset, and tree size is bounded.
    Some([parent[0] + i64::from(x), parent[1] + i64::from(y)])
}

fn contains([x, y, w, h]: [f64; 4], [px, py]: [f64; 2]) -> bool {
    x <= px && px < x + w && y <= py && py < y + h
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
        if x + w + pad <= 0.
            || y + h + pad <= 0.
            || x - pad >= f64::from(viewport[0])
            || y - pad >= f64::from(viewport[1])
        {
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

pub(crate) const FULL_UV: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];

impl Desktop {
    fn overview(
        &self,
        list: &mut DrawList,
        current: usize,
        camera: crate::Camera,
        extent: [u32; 2],
        camera_for: impl Fn(usize) -> crate::Camera,
    ) -> Result<()> {
        let mut labels: Vec<[f64; 3]> = Vec::new();
        let effect = Effect::default();
        let mut paint = |rect, content| -> Result<()> {
            if let Some(rect) = visible_rect(rect, 1., effect, extent)? {
                list.items.push(DrawItem {
                    rect,
                    content,
                    uv: FULL_UV,
                    transition: None,
                    shader: effect.shader,
                    parameters: effect.parameters,
                });
            }
            Ok(())
        };
        for (&id, view) in &self.views {
            if id == current {
                continue;
            }
            let source = camera_for(id);
            let [x, y] = camera.screen_position(source.origin, source.fractional_offset);
            let [w, h] = view
                .size
                .map(|n| f64::from(n) * camera.scale / source.scale);
            if x + w <= 0. || y + h <= 0. || x >= extent[0] as f64 || y >= extent[1] as f64 {
                continue;
            }
            let width = (view.name.len() * 16 + 12) as f64;
            let left = x.max(0.);
            let mut top = y.max(0.);
            for &[a, b, c] in &labels {
                if left < a + c && left + width > a && top < b + 24. && top + 24. > b {
                    top = b + 24.;
                }
            }
            labels.push([left, top, width]);
            paint(
                [left, top, width, 24.],
                Content::Texture(view.label.clone(), 1.),
            )?;
            for rect in [
                [x, y, w, 2.],
                [x, y + h - 2., w, 2.],
                [x, y, 2., h],
                [x + w - 2., y, 2., h],
            ] {
                paint(rect, Content::Solid([0.8, 0.55, 0.18, 0.85]))?;
            }
        }
        Ok(())
    }
}

impl Desktop {
    // Preview the committed surface tree without adding it to output membership or hit testing.
    fn thumbnails(
        &self,
        list: &mut DrawList,
        layout: &Layout,
        current: usize,
        camera: crate::Camera,
        extent: [u32; 2],
        camera_for: impl Fn(usize) -> crate::Camera,
    ) -> Result<()> {
        let [width, height] = extent.map(f64::from);
        let cell = (width / 5.).min(height / 4.).min(240.);
        let mut x = 0.;
        for item in layout.items.iter().rev() {
            let LayoutItem::Window(window) = item else {
                continue;
            };
            if !window.accepts_input {
                continue;
            }
            let root = self.toplevel(window.window)?.wl_surface();
            let Some(bounds) = self.geometry(root) else {
                continue;
            };
            let size = bounds.size();
            let visible = self.views.iter().any(|(&id, view)| {
                let active = id == current;
                let rect = window.target_rect(if active {
                    layout.render_camera
                } else {
                    camera_for(id)
                });
                let [x, y, w, h] = if active {
                    window
                        .transition
                        .map_or_else(|| window.target_rect(camera), |t| t.sample(rect))
                } else {
                    rect
                };
                x + w > 0.
                    && y + h > 0.
                    && x < f64::from(view.size[0])
                    && y < f64::from(view.size[1])
            });
            if visible {
                continue;
            }
            let [w, h] = size.map(f64::from);
            let scale = (cell * 0.9 / w).min(cell * 0.58 / h).min(1.);
            let projection = Projection {
                position: [
                    x + (cell - w * scale) / 2.,
                    height - cell * 0.34 - h * scale / 2.,
                ],
                scale: [scale; 2],
            };
            let mut result = Ok(());
            self.tree(
                root,
                [-bounds.x0, -bounds.y0],
                |surface, content, local, _| {
                    let rect = projection
                        .offset(local)
                        .offset(content.origin.map(i64::from))
                        .rect(content.size.map(f64::from));
                    let effect = Effect::default();
                    match visible_rect(rect, scale, effect, extent) {
                        Ok(Some(rect)) => {
                            list.previews.insert(surface.clone());
                            list.items.push(DrawItem {
                                rect,
                                transition: None,
                                uv: content.uv,
                                content: Content::Texture(content.texture.clone(), content.opacity),
                                shader: effect.shader,
                                parameters: effect.parameters,
                            });
                        }
                        Ok(None) => (),
                        Err(error) => result = Err(error),
                    }
                    result.is_err()
                },
            );
            result?;
            x += cell;
            if x + cell > width {
                break;
            }
        }
        Ok(())
    }
}
