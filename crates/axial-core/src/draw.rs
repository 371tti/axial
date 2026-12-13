use std::{cell::Cell, collections::HashSet};

use axial_renderer::{Content, DrawItem};
use smithay::{
    desktop::{PopupKind, PopupManager},
    input::pointer::{CursorImageStatus, CursorImageSurfaceData},
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::{Logical, Point, Size, Transform},
    wayland::{
        compositor::{
            SurfaceAttributes, SurfaceData, TraversalAction, with_states,
            with_surface_tree_downward,
        },
        shell::xdg::SurfaceCachedState,
    },
};

use crate::{
    Camera, Effect, Layout, LayoutItem, Rect, Result, WindowId,
    desktop::{Desktop, Surface},
};

pub(super) struct DrawList {
    pub items: Vec<DrawItem>,
    pub visible: HashSet<WlSurface>,
}

#[derive(Clone, PartialEq)]
pub(super) struct Hit {
    pub window: WindowId,
    pub surface: WlSurface,
    pub local: [f64; 2],
}

// Keep all input geometry in f64. Only the final visible draw uses f32.
#[derive(Clone, Copy)]
struct Projection {
    position: [f64; 2],
    scale: f64,
}

impl Projection {
    fn new(camera: Camera, world: [i64; 2], fraction: [f64; 2], scale: f64) -> Result<Self> {
        let scale = scale * camera.scale;
        if !scale.is_finite() || scale <= 0. {
            return Err("window scale must be finite and positive".into());
        }
        let position = camera.screen_position(world, fraction);
        if !position.iter().all(|n| n.is_finite()) {
            return Err("nonfinite projected coordinates".into());
        }
        Ok(Self { position, scale })
    }

    fn offset(self, local: [i64; 2]) -> Self {
        let position = [0, 1].map(|i| self.position[i] + local[i] as f64 * self.scale);
        Self { position, ..self }
    }

    fn local(self, pointer: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|i| (pointer[i] - self.position[i]) / self.scale)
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
            size[0] * self.scale,
            size[1] * self.scale,
        ]
    }
}

struct Element<'a> {
    rect: [f64; 4],
    effect: Effect,
    scale: f64,
    source: Source<'a>,
}

enum Source<'a> {
    Solid([f32; 4]),
    Surface(
        WindowId,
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
        mut visit: impl FnMut(Element<'_>) -> Result<bool>,
    ) -> Result<()> {
        let camera = layout.camera;
        if !camera.scale.is_finite()
            || camera.scale <= 0.
            || !camera.fractional_offset.iter().all(|n| n.is_finite())
        {
            return Err("invalid camera transform".into());
        }
        for item in layout.items.iter().rev() {
            match item {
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
                    let projection = Projection::new(camera, [x0, y0], [0.; 2], 1.)?;
                    if visit(Element {
                        rect: projection.rect([w as f64, h as f64]),
                        effect: r.effect,
                        scale: projection.scale,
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
                    let projection =
                        Projection::new(camera, w.origin, w.fractional_offset, w.scale)?;
                    let mut tree = |root: &WlSurface, origin: [i64; 2]| -> Result<bool> {
                        let mut result = Ok(false);
                        self.tree(root, origin, |surface, content, local, state| {
                            let anchor = projection.offset(local);
                            result = visit(Element {
                                rect: anchor
                                    .offset(content.origin.map(i64::from))
                                    .rect(content.size.map(f64::from)),
                                effect: w.effect,
                                scale: projection.scale,
                                source: Source::Surface(w.window, surface, content, anchor, state),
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
                                self.size,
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
        Ok(())
    }

    pub fn hit(&self, layout: &Layout, grab: Option<&WlSurface>) -> Result<Option<Hit>> {
        let mut hit = None;
        self.elements(layout, |element| {
            if grab.is_none() && !contains(element.rect, self.pointer) {
                return Ok(false);
            }
            match element.source {
                Source::Solid(_) if grab.is_none() => return Ok(true),
                Source::Surface(window, surface, _, anchor, state) => {
                    let local = anchor.local(self.pointer);
                    let accepts = if let Some(grab) = grab {
                        grab == surface
                    } else {
                        // The traversal already holds this surface's lock.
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
                            surface: surface.clone(),
                            local,
                        });
                        return Ok(true);
                    }
                }
                _ => {}
            }
            Ok(false)
        })?;
        Ok(hit)
    }

    pub fn draw(&self, layout: &Layout) -> Result<DrawList> {
        let mut list = DrawList {
            items: Vec::new(),
            visible: HashSet::new(),
        };
        let pointer = self.pointer.map(f64::floor);
        let effect = Effect::default();
        match &self.cursor {
            CursorImageStatus::Hidden => {}
            CursorImageStatus::Named(_) => {
                list.items.push(DrawItem {
                    rect: [pointer[0] as f32, pointer[1] as f32, 14., 22.],
                    uv: uv(Transform::Normal),
                    content: Content::Texture(self.arrow.clone()),
                    shader: effect.shader,
                    parameters: effect.parameters,
                });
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
                            scale: 1.,
                        }
                        .offset(local)
                        .rect(content.size.map(f64::from));
                        match visible_rect(rect, 1., effect, self.size) {
                            Ok(Some(rect)) => {
                                list.visible.insert(surface.clone());
                                list.items.push(DrawItem {
                                    rect,
                                    uv: uv(content.transform),
                                    content: Content::Texture(content.texture.clone()),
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
        self.elements(layout, |element| {
            let Some(rect) = visible_rect(element.rect, element.scale, element.effect, self.size)?
            else {
                return Ok(false);
            };
            let (content, uv) = match element.source {
                Source::Solid(color) => (Content::Solid(color), [[0.; 2]; 4]),
                Source::Surface(_, surface, content, _, _) => {
                    list.visible.insert(surface.clone());
                    (
                        Content::Texture(content.texture.clone()),
                        uv(content.transform),
                    )
                }
            };
            list.items.push(DrawItem {
                rect,
                uv,
                content,
                shader: element.effect.shader,
                parameters: element.effect.parameters,
            });
            Ok(false)
        })?;
        // Paint back to front, including the software cursor and its children.
        list.items.reverse();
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
    // Leave at least one significant fractional bit in the f32 vertex coordinates.
    if bounds.iter().any(|v| v.abs() >= 8_388_608.) {
        return Err("visible rectangle exceeds supported coordinate precision".into());
    }
    Ok(Some(rect.map(|v| v as f32)))
}

fn uv(transform: Transform) -> [[f32; 2]; 4] {
    let size = Size::<f32, Logical>::from((1., 1.));
    [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|p| {
        let q = Point::from(p).to_buffer(1., transform, &size);
        [q.x, q.y]
    })
}
