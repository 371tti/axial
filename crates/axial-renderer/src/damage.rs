use ash::vk;
use smallvec::{SmallVec, smallvec};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{Content, DrawItem, RenderTarget, Rotation, ShaderId, Transition};

pub(super) type DrawMask = u16;
const MAX_RECTS: usize = DrawMask::BITS as usize;

// Identities are unique across sources and branches (including SHM snapshots).
// Only rectangles are retained. A slow consumer outside this window repaints in full.
fn generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub(super) struct History {
    revision: u64,
    changes: VecDeque<(u64, Region)>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            revision: generation(),
            changes: VecDeque::new(),
        }
    }
}

impl History {
    pub(super) fn advance(&mut self, change: Region) {
        if self.changes.len() == 8 {
            self.changes.pop_front();
        }
        self.changes.push_back((self.revision, change));
        self.revision = generation();
    }

    fn since(&self, revision: u64) -> Option<impl Iterator<Item = Area>> {
        let start = if self.revision == revision {
            self.changes.len()
        } else {
            self.changes.iter().position(|(id, _)| *id == revision)?
        };
        Some(
            self.changes
                .range(start..)
                .flat_map(|(_, region)| region.iter()),
        )
    }

    pub fn next(&self, damage: Region) -> Self {
        let mut next = self.clone();
        next.advance(damage);
        next
    }
}

#[derive(Default)]
struct Layer {
    snapshot: Vec<Placement>,
    history: History,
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
    pub(super) damage_rects: usize,
    pub revision: Revision,
}

// Retain geometry and immutable blur regions, never a texture or its buffer lease.
type Placement = DrawItem<u64>;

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
    fn placement(&self) -> Placement {
        Placement {
            rect: self.rect,
            clip: self.clip,
            uv: self.uv,
            transition: self.transition,
            shader: self.shader,
            parameters: self.parameters,
            content: match &self.content {
                Content::Solid(c) => Content::Solid(*c),
                Content::Decoration(d) => Content::Decoration(*d),
                Content::Texture(t, a) => Content::Texture(t.history.revision, *a),
                Content::Blur(regions) => Content::Blur(regions.clone()),
            },
        }
    }
}

impl<T> DrawItem<T> {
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
    fn patch(&self, item: &DrawItem, mut changed: impl FnMut([f32; 4])) -> Option<()> {
        let (Content::Texture(old, a), Content::Texture(texture, b)) =
            (&self.content, &item.content)
        else {
            return None;
        };
        if *old == texture.history.revision
            || a != b
            || self.rect != item.rect
            || self.clip != item.clip
            || self.uv != item.uv
            // A changed edge texel can affect an entire extended strip.
            || self.parameters != [0.; 4]
            || item.parameters != [0.; 4]
            || self.transition.is_some()
            || item.transition.is_some()
            || self.shader != ShaderId::DEFAULT
            || item.shader != ShaderId::DEFAULT
        {
            return None;
        }
        for area in texture.history.since(*old)? {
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
            changed([x + l * w, y + t * h, (r - l) * w, (b - t) * h]);
        }
        Some(())
    }
}

impl Layer {
    fn matches(&self, items: &[DrawItem], overlay: bool) -> bool {
        self.snapshot.len() == items.len() + usize::from(overlay)
            && self
                .snapshot
                .iter()
                .zip(items)
                .all(|(a, b)| *a == b.placement())
    }

    fn remember(&mut self, items: &[DrawItem]) {
        self.snapshot.clear();
        self.snapshot.extend(items.iter().map(DrawItem::placement));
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

#[derive(Default, Clone)]
pub(super) struct Region(pub SmallVec<[[u32; 4]; 1]>);

impl Region {
    pub fn new(rects: &[[u32; 4]]) -> Self {
        let Some((&first, rest)) = rects.split_first() else {
            return Self::default();
        };
        let mut region = Self(SmallVec::with_capacity(rects.len().min(MAX_RECTS)));
        // Try consecutive input rectangles before searching the whole region.
        // The estimate is exact for disjoint boxes. include still resolves overlaps.
        let mut pending = Area(first);
        for &rect in rest {
            let next = Area(rect);
            let merged = pending.union(next);
            let (a, b) = (pending.pixels(), next.pixels());
            let extra = (merged.pixels() - a).saturating_sub(b);
            if extra <= 512.min(a.min(b) / 4) {
                pending = merged;
            } else {
                region.include(pending);
                pending = next;
            }
        }
        region.include(pending);
        region
    }

    pub fn iter(&self) -> impl Iterator<Item = Area> + '_ {
        self.0.iter().copied().map(Area)
    }

    fn include(&mut self, mut next: Area) {
        loop {
            // At capacity, merge into the area that adds the fewest undamaged pixels.
            // The enlarged box may overlap other areas, so check again.
            let mut cheapest = (u64::MAX, 0);
            for (i, area) in self.iter().enumerate() {
                let merged = area.union(next);
                if area.intersects(next) || merged.pixels() == area.pixels() + next.pixels() {
                    cheapest = (0, i);
                    break;
                }
                cheapest = cheapest.min((merged.pixels() - area.pixels(), i));
            }
            if cheapest.0 != 0 && self.0.len() < MAX_RECTS {
                self.0.push(next.0);
                return;
            }
            next = next.union(Area(self.0.swap_remove(cheapest.1)));
        }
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
    fn update(
        &mut self,
        items: &[DrawItem],
        size: vk::Extent2D,
        pipelines: &[super::Pipeline],
    ) -> usize {
        let old = &self.snapshot;
        let mut areas = Region::default();
        let mut count = 0;
        let mut changed = |rect| {
            if let Some(area) = bounds(size, rect) {
                count += 1;
                areas.include(area);
            }
        };
        // Retain a common suffix across insertions and removals.
        let unchanged = |a: &Placement, b: &DrawItem| {
            pipelines.get(b.shader.0).is_some_and(|p| !p.uses_time) && *a == b.placement()
        };
        let suffix = old
            .iter()
            .rev()
            .zip(items.iter().rev())
            .take_while(|(a, b)| unchanged(a, b))
            .count();
        if old.len() == suffix && items.len() == suffix {
            return 0;
        }
        for i in 0..old.len().max(items.len()) - suffix {
            let a = old[..old.len() - suffix].get(i);
            let b = items[..items.len() - suffix].get(i);
            if a.zip(b).is_some_and(|(a, b)| unchanged(a, b)) {
                continue;
            }
            if a.zip(b)
                .and_then(|(a, b)| a.patch(b, &mut changed))
                .is_some()
            {
                continue;
            }
            if let Some(a) = a {
                changed(a.coverage());
            }
            if let Some(b) = b {
                changed(b.coverage());
            }
        }

        if !areas.0.is_empty() {
            // Propagate visible changes in paint order. Capture needs the blur
            // output, not the extra input pixels required to rebuild it.
            for (input, output) in blurs(items, size) {
                if areas.iter().any(|a| a.intersects(input)) {
                    areas.include(output);
                }
            }
            self.history.advance(areas);
        }
        self.remember(items);
        count
    }

    fn accumulate(&self, from: u64, areas: &mut Region) -> Option<()> {
        for area in self.history.since(from)? {
            areas.include(area);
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
        let mut damage_rects = self.content.update(content, extent, &renderer.pipelines);
        let cursor = cursors.map(|_| {
            damage_rects += self.cursors.update(tail, extent, &renderer.pipelines);
            self.cursors.history.revision
        });
        let revision = (self.content.history.revision, cursor);
        Frame {
            id,
            damage_rects,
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
    fn accumulate(&self, (content, cursors): Revision, areas: &mut Region) -> Option<()> {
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
                    areas.include(area);
                }
            }
        }
        Some(())
    }

    fn damage(&self, previous: Option<Revision>) -> Region {
        let size = self.source.extent;
        let mut areas = Region::default();
        if previous
            .and_then(|r| self.accumulate(r, &mut areas))
            .is_none()
        {
            return Region(smallvec![[0, 0, size.width, size.height]]);
        }
        areas
    }

    pub fn capture_damage(&self, previous: Revision) -> Option<[u32; 4]> {
        let Area([l, t, r, b]) = self.damage(Some(previous)).iter().reduce(Area::union)?;
        Some([l, t, r - l, b - t])
    }

    pub(super) fn redraw(&self, target: &RenderTarget) -> Region {
        let mut areas = self.damage(target.revision);
        if areas.0.is_empty() {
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
            areas.include(footprints.swap_remove(i));
        }

        for rect in &mut areas.0 {
            *rect = target.rotate(Area(*rect)).0;
        }
        areas
    }
}
