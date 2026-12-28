use super::{Area, Geometry, History, Layer, Region, ShaderEffect, bounds};
use crate::{Content, DrawItem, Image, ShaderId};
use smallvec::SmallVec;

// Retain geometry and immutable blur regions, never a texture or its buffer lease.
pub(super) type Placement = DrawItem<u64>;

impl<T: Image> DrawItem<T> {
    fn placement(&self) -> Placement {
        Placement {
            rect: self.rect,
            opaque: self.opaque.clone(),
            clip: self.clip,
            uv: self.uv,
            transition: self.transition,
            shader: self.shader,
            parameters: self.parameters,
            content: match &self.content {
                Content::Solid(c) => Content::Solid(*c),
                Content::Decoration(d) => Content::Decoration(*d),
                Content::Texture(t, a) => Content::Texture(t.history().revision, *a),
                Content::Blur(regions, radius) => Content::Blur(regions.clone(), *radius),
            },
        }
    }
}

fn envelope([x, y, w, h]: [f32; 4], [a, b, c, d]: [f32; 4]) -> [f32; 4] {
    let l = x.min(a);
    let t = y.min(b);
    [l, t, (x + w).max(a + c) - l, (y + h).max(b + d) - t]
}

impl<T> DrawItem<T> {
    fn single_quad(&self) -> bool {
        self.transition.is_none() && !matches!(self.content, Content::Blur(..))
    }

    pub fn rects(&self) -> &[[f32; 4]] {
        match &self.content {
            Content::Blur(regions, _) => regions,
            _ => std::slice::from_ref(&self.rect),
        }
    }

    // Blur fragments share one backdrop, but the gaps between them never sample it.
    // Bound both endpoints of a transition before clipping to the output.
    pub fn coverage(&self) -> impl Iterator<Item = [f32; 4]> + '_ {
        self.rects().iter().map(|&rect| match self.transition {
            Some(t) => envelope(rect, t.from),
            None => rect,
        })
    }

    // When the blur itself moves, rebuild its shared backdrop in one pass.
    pub(super) fn bounds(&self) -> [f32; 4] {
        self.coverage().reduce(envelope).unwrap_or(self.rect)
    }
}

impl Placement {
    fn stationary(&self, item: &DrawItem<impl Image>) -> bool {
        self.rect == item.rect && self.single_quad() && item.single_quad()
    }

    // Compare the entire placement with just the image revision advanced.
    // Custom sampling and extended crop edges can affect more than one texel.
    fn patches(
        &mut self,
        next: &Placement,
        item: &DrawItem<impl Image>,
        mut emit: impl FnMut([f32; 4]),
    ) -> Option<()> {
        let (Content::Texture(old, _), Content::Texture(texture, _)) =
            (&mut self.content, &item.content)
        else {
            return None;
        };
        let history = texture.history();
        let from = std::mem::replace(old, history.revision);
        if from == history.revision
            || self != next
            || self.shader != ShaderId::DEFAULT
            || self.parameters != [0.; 4]
        {
            return None;
        }
        for area in history.since(from)?.flat_map(Region::iter) {
            // Linear filtering can read one texel outside the changed rectangle.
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
            emit([x + l * w, y + t * h, (r - l) * w, (b - t) * h]);
        }
        Some(())
    }
}

// Realign the previous paint order before comparing content. A contiguous
// swap changes only overlaps between the two blocks.
fn align(
    old: &mut Vec<Placement>,
    items: &[DrawItem<impl Image>],
    size: [u32; 2],
    mut add: impl FnMut(Area),
) -> std::ops::Range<usize> {
    let (mut a, mut b) = (old.len(), items.len());
    while a > 0 && b > 0 && old[a - 1].rect == items[b - 1].rect {
        a -= 1;
        b -= 1;
    }
    // Splice only the unmatched tail of the middle. Compare the aligned suffix
    // as usual, since an unchanged rectangle can still have new pixels.
    let start = a.min(b);
    if a != b {
        let insert = items[start..b].iter().map(DrawItem::placement);
        for removed in old.splice(start..a, insert) {
            if let Some(area) = bounds(size, removed.bounds()) {
                add(area);
            }
        }
    } else if let Some(first) = (0..a).find(|&i| old[i].rect != items[i].rect) {
        align_swap(&mut old[first..a], &items[first..a], size, add);
    }
    start..b
}

fn align_swap(
    old: &mut [Placement],
    new: &[DrawItem<impl Image>],
    size: [u32; 2],
    add: impl FnMut(Area),
) {
    // Repeated rectangles may suggest a false split. Require a complete match.
    let Some(n) = old.iter().position(|p| p.rect == new[0].rect) else {
        return;
    };
    let (x, y) = old.split_at(n);
    if !y.iter().chain(x).zip(new).all(|(p, q)| p.stationary(q)) {
        return;
    }
    let (small, large) = if x.len() < y.len() { (x, y) } else { (y, x) };
    let hull = small
        .iter()
        .filter_map(|p| bounds(size, p.rect))
        .reduce(Area::union);
    large
        .iter()
        .filter_map(|p| hull?.intersection(bounds(size, p.rect)?))
        .for_each(add);
    old.rotate_left(n);
}

impl Layer {
    pub(super) fn matches(&self, items: &[DrawItem<impl Image>], overlay: bool) -> bool {
        self.snapshot.len() == items.len() + usize::from(overlay)
            && self
                .snapshot
                .iter()
                .zip(items)
                .all(|(a, b)| *a == b.placement())
    }

    pub(super) fn update(
        &mut self,
        items: &[DrawItem<impl Image>],
        size: [u32; 2],
        shader: impl Fn(ShaderId) -> ShaderEffect,
        geometry: &Geometry,
        reset: bool,
    ) -> usize {
        let old = &mut self.snapshot;
        if reset {
            old.clear();
            old.extend(items.iter().map(DrawItem::placement));
            self.history = History::default();
            return old
                .iter()
                .filter(|p| bounds(size, p.bounds()).is_some())
                .count();
        }
        let mut areas = Region::default();
        let mut count = 0;
        let inserted = align(old, items, size, |area| {
            areas.include(area);
            count += 1;
        });
        // Collect edits below opaque items in paint order.
        let mut patches = SmallVec::<[(usize, Area); 8]>::new();
        let mut record = |rect, slot: Option<usize>| {
            let Some(area) = bounds(size, rect) else {
                return;
            };
            count += 1;
            if let Some(index) = slot
                && index < geometry.top_cover
            {
                // A later edit already repaints everything it encloses. Any
                // cover above it also hides those pixels on every lower layer.
                while patches
                    .last()
                    .is_some_and(|&(_, prev)| area.union(prev) == area)
                {
                    patches.pop();
                }
                patches.push((index, area));
            } else {
                areas.include(area);
            }
        };
        for (i, (prev, item)) in old.iter_mut().zip(items).enumerate() {
            if inserted.contains(&i) {
                record(prev.bounds(), None);
                continue;
            }
            let next = item.placement();
            if *prev == next && shader(item.shader) == ShaderEffect::Static {
                continue;
            }
            if !prev.stationary(item) {
                // Test both positions against current foreground covers.
                // A cover that moved or changed records its own damage.
                let slot = (prev.single_quad() && item.single_quad()).then_some(i);
                record(prev.bounds(), slot);
                record(next.bounds(), slot);
            } else if prev.patches(&next, item, |r| record(r, Some(i))).is_none() {
                record(item.rect, Some(i));
            }
            *prev = next;
        }

        geometry.visible_damage(&patches, &mut areas);
        if !areas.0.is_empty() {
            // Capture needs the blur output. Only redraw needs the entire input.
            for &(input, output) in &geometry.blurs {
                if areas.intersects(input) {
                    areas.include(output);
                }
            }
            self.history.advance(areas);
        }
        count
    }
}
