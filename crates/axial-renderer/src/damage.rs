use ash::vk;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{Content, DrawItem, RenderTarget, Rotation, ShaderId, Transition};

// Identities are unique across sources and branches (including SHM snapshots).
// Only rectangles are retained. A slow consumer outside this window repaints in full.
fn generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub(super) struct History<T = Area> {
    revision: u64,
    changes: VecDeque<(u64, T)>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            revision: generation(),
            changes: VecDeque::new(),
        }
    }
}

impl<T> History<T> {
    pub(super) fn advance(&mut self, change: T) {
        if self.changes.len() == 8 {
            self.changes.pop_front();
        }
        self.changes.push_back((self.revision, change));
        self.revision = generation();
    }

    fn since(&self, revision: u64) -> Option<impl Iterator<Item = &T>> {
        let start = if self.revision == revision {
            self.changes.len()
        } else {
            self.changes.iter().position(|(id, _)| *id == revision)?
        };
        Some(self.changes.range(start..).map(|(_, change)| change))
    }
}

impl History {
    pub fn next(&self, damage: [u32; 4]) -> Self {
        let mut next = self.clone();
        next.advance(Area(damage));
        next
    }
}

#[derive(Default)]
struct Layer {
    snapshot: Vec<Placement>,
    history: History<Vec<Area>>,
}

/// One logical scene, shared by the scanout and capture images of this source.
#[derive(Default)]
pub struct Composition {
    content: Layer,
    cursors: Layer,
    extent: vk::Extent2D,
    shaders: u64,
    unbounded: bool,
}

/// The capture protocol stores this opaque pair without retaining GPU resources.
pub type Revision = (u64, Option<u64>);

pub struct Frame<'a> {
    pub(super) id: super::RenderTargetId,
    pub(super) items: &'a [DrawItem],
    source: &'a Composition,
    pub(super) nonlocal: Option<&'static str>,
    pub(super) started: Option<std::time::Instant>,
    pub revision: Revision,
}

struct Placement {
    rect: [f32; 4],
    uv: [[f32; 2]; 4],
    transition: Option<Transition>,
    shader: ShaderId,
    parameters: [f32; 4],
    content: Material,
}

enum Material {
    Solid([f32; 4]),
    Texture(u64, f32),
    Blur(Vec<[f32; 4]>),
}

// Both endpoints bound every interpolated edge for a non-overshooting curve.
// Compute this envelope before clipping: both endpoints can lie off screen.
fn coverage(rect: [f32; 4], transition: Option<Transition>, blur: Option<&[[f32; 4]]>) -> [f32; 4] {
    let mut bounds = blur
        .and_then(|regions| regions.first().copied())
        .unwrap_or(rect);
    for [x, y, w, h] in blur
        .into_iter()
        .flatten()
        .copied()
        .chain(transition.map(|t| t.from))
    {
        let [a, b, c, d] = bounds;
        let l = x.min(a);
        let t = y.min(b);
        bounds = [l, t, (x + w).max(a + c) - l, (y + h).max(b + d) - t];
    }
    bounds
}

impl DrawItem {
    pub(super) fn coverage(&self) -> [f32; 4] {
        coverage(
            self.rect,
            self.transition,
            match &self.content {
                Content::Blur(regions) => Some(regions),
                _ => None,
            },
        )
    }
}

impl Placement {
    // Only an unchanged standard quad can map changed texels directly back
    // to output pixels. Include one texel of support for linear filtering.
    fn patch(&self, item: &DrawItem) -> Option<[f32; 4]> {
        let (Material::Texture(old, a), Content::Texture(texture, b)) =
            (&self.content, &item.content)
        else {
            return None;
        };
        if a != b
            || self.rect != item.rect
            || self.uv != item.uv
            || self.transition.is_some()
            || item.transition.is_some()
            || self.shader != ShaderId::DEFAULT
            || item.shader != ShaderId::DEFAULT
        {
            return None;
        }
        let area = texture.history.since(*old)?.copied().reduce(Area::union)?;
        let axis = |corner: usize| {
            let i = usize::from(self.uv[corner][0] == self.uv[0][0]);
            let n = texture.size()[i] as f32;
            let origin = self.uv[0][i] * n;
            let span = self.uv[corner][i] * n - origin;
            let start = (area.0[i] as f32 - 1. - origin) / span;
            let end = (area.0[i + 2] as f32 + 1. - origin) / span;
            [start.min(end).clamp(0., 1.), start.max(end).clamp(0., 1.)]
        };
        let [l, r] = axis(1);
        let [t, b] = axis(3);
        let [x, y, w, h] = item.rect;
        Some([x + l * w, y + t * h, (r - l) * w, (b - t) * h])
    }

    fn matches(&self, item: &DrawItem) -> bool {
        self.rect == item.rect
            && self.uv == item.uv
            && self.transition == item.transition
            && self.shader == item.shader
            && self.parameters == item.parameters
            && match (&self.content, &item.content) {
                (Material::Solid(a), Content::Solid(b)) => a == b,
                (Material::Texture(old, a), Content::Texture(t, b)) => {
                    *old == t.history.revision && a == b
                }
                (Material::Blur(a), Content::Blur(b)) => a == b,
                _ => false,
            }
    }
}

impl Layer {
    fn matches(&self, items: &[DrawItem], overlay: bool) -> bool {
        self.snapshot.len() == items.len() + usize::from(overlay)
            && self.snapshot.iter().zip(items).all(|(a, b)| a.matches(b))
    }

    fn remember(&mut self, items: &[DrawItem]) {
        self.snapshot.clear();
        self.snapshot.extend(items.iter().map(|item| Placement {
            rect: item.rect,
            uv: item.uv,
            transition: item.transition,
            shader: item.shader,
            parameters: item.parameters,
            content: match &item.content {
                Content::Solid(c) => Material::Solid(*c),
                Content::Texture(t, a) => Material::Texture(t.history.revision, *a),
                Content::Blur(regions) => Material::Blur(regions.clone()),
            },
        }));
    }
}

// Half-open pixel bounds, logical until the final rotation. Each bit of a draw mask names one
// disjoint area. Coalesce overlaps before recording so alpha is applied once.
#[derive(Clone, Copy)]
pub(super) struct Area(pub(super) [u32; 4]);

impl Area {
    fn union(self, other: Self) -> Self {
        let [l, t, r, b] = self.0;
        let [x, y, u, v] = other.0;
        Self([l.min(x), t.min(y), r.max(u), b.max(v)])
    }

    pub fn intersects(self, other: Self) -> bool {
        let [l, t, r, b] = self.0;
        let [x, y, u, v] = other.0;
        l < u && x < r && t < v && y < b
    }

    pub fn rect(self) -> vk::Rect2D {
        let [l, t, r, b] = self.0;
        vk::Rect2D {
            offset: vk::Offset2D {
                x: l as i32,
                y: t as i32,
            },
            extent: vk::Extent2D {
                width: r - l,
                height: b - t,
            },
        }
    }

    pub fn pixels(self) -> u64 {
        let [l, t, r, b] = self.0;
        u64::from(r - l) * u64::from(b - t)
    }
}

fn include(areas: &mut Vec<Area>, mut next: Area) {
    loop {
        // At capacity, merge into the area that adds the fewest undamaged pixels.
        // The enlarged box may overlap other areas, so check again.
        let mut cheapest = (u64::MAX, 0);
        for (i, &area) in areas.iter().enumerate() {
            let merged = area.union(next);
            if area.intersects(next) || merged.pixels() == area.pixels() + next.pixels() {
                cheapest = (0, i);
                break;
            }
            cheapest = cheapest.min((merged.pixels() - area.pixels(), i));
        }
        if cheapest.0 != 0 && areas.len() < u8::BITS as usize {
            areas.push(next);
            return;
        }
        next = next.union(areas.swap_remove(cheapest.1));
    }
}

fn bounds(size: vk::Extent2D, [x, y, w, h]: [f32; 4]) -> Option<Area> {
    let x0 = (x.floor() as u32).min(size.width);
    let x1 = ((x + w).ceil() as u32).min(size.width);
    let y0 = (y.floor() as u32).min(size.height);
    let y1 = ((y + h).ceil() as u32).min(size.height);
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    Some(Area([x0, y0, x1, y1]))
}

impl RenderTarget {
    pub(super) fn bounds(&self, rect: [f32; 4]) -> Option<Area> {
        bounds(self.logical_extent(), rect).map(|area| self.rotate(area))
    }

    fn rotate(&self, Area([x0, y0, x1, y1]): Area) -> Area {
        let vk::Extent3D { width, height, .. } = self.image.extent;
        Area(match self.rotation {
            Rotation::Normal => [x0, y0, x1, y1],
            Rotation::Clockwise => [width - y1, x0, width - y0, x1],
            Rotation::Half => [width - x1, height - y1, width - x0, height - y0],
            Rotation::Counterclockwise => [y0, height - x1, y1, height - x0],
        })
    }
}

impl Layer {
    fn update(&mut self, items: &[DrawItem], size: vk::Extent2D, pipelines: &[super::Pipeline]) {
        let old = &self.snapshot;
        let mut areas = Vec::new();
        let mut changed = |rect| {
            if let Some(area) = bounds(size, rect) {
                include(&mut areas, area);
            }
        };
        // Retain a common suffix across insertions and removals.
        let unchanged = |a: &Placement, b: &DrawItem| {
            pipelines.get(b.shader.0).is_some_and(|p| !p.uses_time) && a.matches(b)
        };
        let suffix = old
            .iter()
            .rev()
            .zip(items.iter().rev())
            .take_while(|(a, b)| unchanged(a, b))
            .count();
        if old.len() == suffix && items.len() == suffix {
            return;
        }
        for i in 0..old.len().max(items.len()) - suffix {
            let a = old[..old.len() - suffix].get(i);
            let b = items[..items.len() - suffix].get(i);
            if a.zip(b).is_some_and(|(a, b)| unchanged(a, b)) {
                continue;
            }
            if let Some(rect) = a.zip(b).and_then(|(a, b)| a.patch(b)) {
                changed(rect);
                continue;
            }
            if let Some(a) = a {
                changed(coverage(
                    a.rect,
                    a.transition,
                    match &a.content {
                        Material::Blur(regions) => Some(regions),
                        _ => None,
                    },
                ));
            }
            if let Some(b) = b {
                changed(b.coverage());
            }
        }

        if !areas.is_empty() {
            // Propagate visible changes in paint order. Capture needs the blur
            // output, not the extra input pixels required to rebuild it.
            for (input, output) in blurs(items, size) {
                if areas.iter().any(|a| a.intersects(input)) {
                    include(&mut areas, output);
                }
            }
            self.history.advance(areas);
        }
        self.remember(items);
    }

    fn accumulate(&self, from: u64, areas: &mut Vec<Area>) -> Option<()> {
        for &area in self.history.since(from)?.flatten() {
            include(areas, area);
        }
        Some(())
    }
}

impl Composition {
    pub fn matches(&self, items: &[DrawItem], cursors: Option<usize>, overlay: bool) -> bool {
        let (content, tail) = items.split_at(cursors.unwrap_or(items.len()));
        self.content.matches(content, overlay)
            && (cursors.is_none() || self.cursors.matches(tail, false))
    }

    // A cursor-free observation never replaces the last visible cursor state.
    pub fn prepare<'a>(
        &'a mut self,
        renderer: &super::Renderer,
        id: super::RenderTargetId,
        items: &'a [DrawItem],
        cursors: Option<usize>,
    ) -> Frame<'a> {
        let started = renderer.timing.map(|_| std::time::Instant::now());
        let extent = renderer.targets[&id].logical_extent();
        let nonlocal = renderer.nonlocal(items);
        if self.extent != extent
            || self.shaders != renderer.shader_epoch
            || self.unbounded
            || nonlocal.is_some()
        {
            *self = Self {
                extent,
                shaders: renderer.shader_epoch,
                unbounded: nonlocal.is_some(),
                ..Self::default()
            };
        }
        let (content, tail) = items.split_at(cursors.unwrap_or(items.len()));
        self.content.update(content, extent, &renderer.pipelines);
        let cursor = cursors.map(|_| {
            self.cursors.update(tail, extent, &renderer.pipelines);
            self.cursors.history.revision
        });
        let revision = (self.content.history.revision, cursor);
        Frame {
            id,
            items,
            source: self,
            started,
            nonlocal,
            revision,
        }
    }
}

fn blurs(items: &[DrawItem], size: vk::Extent2D) -> impl Iterator<Item = (Area, Area)> {
    items
        .iter()
        .filter(|i| matches!(i.content, Content::Blur(_)))
        .filter_map(move |item| {
            let [x, y, w, h] = item.coverage();
            Some((
                bounds(size, [x - 2., y - 2., w + 4., h + 4.])?,
                bounds(size, [x, y, w, h])?,
            ))
        })
}

impl Frame<'_> {
    fn accumulate(&self, (content, cursors): Revision, areas: &mut Vec<Area>) -> Option<()> {
        self.source.content.accumulate(content, areas)?;
        let layer = &self.source.cursors;
        if let Some(from) = cursors {
            layer.accumulate(from, areas)?;
        }
        // Switching modes paints or erases the entire cursor footprint, even
        // when the pointer hasn't moved. Older positions are covered above.
        if cursors.is_some() != self.revision.1.is_some() {
            for item in &layer.snapshot {
                if let Some(area) = bounds(
                    self.source.extent,
                    coverage(item.rect, item.transition, None),
                ) {
                    include(areas, area);
                }
            }
        }
        Some(())
    }

    fn damage(&self, previous: Option<Revision>) -> Vec<Area> {
        let size = self.source.extent;
        let mut areas = Vec::new();
        if previous
            .and_then(|r| self.accumulate(r, &mut areas))
            .is_none()
        {
            return vec![Area([0, 0, size.width, size.height])];
        }
        areas
    }

    pub fn capture_damage(&self, previous: Revision) -> Option<[u32; 4]> {
        let Area([l, t, r, b]) = self
            .damage(Some(previous))
            .into_iter()
            .reduce(Area::union)?;
        Some([l, t, r - l, b - t])
    }

    pub(super) fn redraw(&self, target: &RenderTarget) -> Vec<Area> {
        let mut areas = self.damage(target.revision);
        if areas.is_empty() {
            return areas;
        }
        // A redraw reconstructs the entire input of each intersecting blur.
        // Expanded areas can also touch blurs lower in the paint order.
        let mut footprints: Vec<_> = blurs(self.items, self.source.extent)
            .map(|(input, _)| input)
            .collect();
        while let Some(i) = footprints
            .iter()
            .position(|f| areas.iter().any(|a| a.intersects(*f)))
        {
            include(&mut areas, footprints.swap_remove(i));
        }

        for area in &mut areas {
            *area = target.rotate(*area);
        }
        areas
    }
}
