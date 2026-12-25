use super::{Area, Content, DrawItem, DrawMask, Region, ShaderId, blur_input};
use ash::vk;
use smallvec::{SmallVec, smallvec};
use std::cell::OnceCell;

// Translate only rounded endpoints. Translating floats before rounding can
// erase a fractional edge and turn a partially covered pixel into an opaque one.
fn pixel_rect([x, y]: [u32; 2], [l, t, r, b]: [f32; 4]) -> Option<Area> {
    let rect = [
        x.saturating_add_signed(l as i32),
        y.saturating_add_signed(t as i32),
        x.saturating_add_signed(r as i32),
        y.saturating_add_signed(b as i32),
    ];
    (rect[0] < rect[2] && rect[1] < rect[3]).then_some(Area(rect))
}

fn outside(origin: [u32; 2], [x, y, w, h]: [f32; 4]) -> Option<Area> {
    pixel_rect(
        origin,
        [x.floor(), y.floor(), (x + w).ceil(), (y + h).ceil()],
    )
}

// A rectangular window with rounded corners needs at most two strips.
// Opaque regions with holes can contribute more, never merge across a hole.
type Cover = SmallVec<[Area; 2]>;

fn cover(item: &DrawItem, origin: [u32; 2]) -> Cover {
    let mut cover = Cover::new();
    if item.shader != ShaderId::DEFAULT {
        return cover;
    }
    let full = [[0., 0., 1., 1.]];
    let regions = match &item.content {
        Content::Solid(c) if c[3] == 1. => &full[..],
        Content::Texture(t, 1.) if t.is_opaque() => &full[..],
        Content::Texture(_, 1.) => item.opaque.as_deref().unwrap_or_default(),
        _ => return cover,
    };
    if regions.is_empty() {
        return cover;
    }
    let inside = |[x, y, w, h]: [f32; 4]| {
        pixel_rect(
            origin,
            [x.ceil(), y.ceil(), (x + w).floor(), (y + h).floor()],
        )
    };
    // Keep the moving edge out of the guaranteed interior.
    let mut rect = item.rect;
    let mut inset = [0.; 2];
    if let Some(t) = item.transition {
        let k = t.easing.value();
        rect = std::array::from_fn(|i| t.from[i] + (rect[i] - t.from[i]) * k);
        inset = [1.; 2];
    }
    let [x, y, w, h] = rect;
    if regions != full
        && let Content::Texture(texture, _) = &item.content
    {
        // Minification filters across internal region edges. Leave one source
        // texel on each side, taking the buffer transform and UV crop into account.
        let size = texture.size();
        let [tw, th] = [1, 3].map(|corner| {
            (0..2)
                .map(|i| (item.uv[corner][i] - item.uv[0][i]).abs() * size[i] as f32)
                .sum::<f32>()
        });
        if tw > w || th > h {
            inset[0] += w / tw;
            inset[1] += h / th;
        }
    }
    let strips = item.clip.map(|c| {
        let [x, y, w, h] = c.frame;
        let r = c.corners.into_iter().fold(0., f32::max).ceil();
        [[x + r, y, w - 2. * r, h], [x, y + r, w, h - 2. * r]].map(inside)
    });
    let [dx, dy] = inset;
    for &[l, t, rw, rh] in regions {
        let Some(part) = inside([
            x + l * w + dx,
            y + t * h + dy,
            rw * w - 2. * dx,
            rh * h - 2. * dy,
        ]) else {
            continue;
        };
        if let Some(strips) = strips {
            cover.extend(
                strips
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.intersection(part)),
            );
        } else {
            cover.push(part);
        }
    }
    cover
}

// Cutting disjoint rectangles preserves disjointness. Keep the original
// visible piece if a split would exceed the budget, never discard a pixel.
fn subtract(parts: &mut Region, cover: Area) {
    for i in (0..parts.0.len()).rev() {
        let a = Area(parts.0[i]);
        let Some(Area([l, t, r, b])) = a.intersection(cover) else {
            continue;
        };
        let [x, y, u, v] = a.0;
        let pieces = [[x, y, u, t], [x, b, u, v], [x, t, l, b], [r, t, u, b]]
            .into_iter()
            .filter(|[l, t, r, b]| l < r && t < b);
        if parts.0.len() - 1 + pieces.clone().count() > DrawMask::BITS as usize {
            continue;
        }
        parts.0.swap_remove(i);
        parts.0.extend(pieces);
    }
}

fn expose(area: Area, front: impl Iterator<Item = Area>) -> Region {
    let mut parts = Region(smallvec![area.0]);
    for cover in front {
        subtract(&mut parts, cover);
        if parts.0.is_empty() {
            break;
        }
    }
    parts
}

#[derive(Default)]
struct Element {
    rect: Option<Area>,
    opaque: Cover,
    // Only hide layers painted after the last blur reading under this cover.
    covers_from: usize,
    visible: OnceCell<Region>,
}

/// Reusable geometry in paint order. Contains no textures, IDs or damage
/// history. Two cameras may share it even when their draw lists diverge.
#[derive(Default)]
pub struct Occlusion {
    elements: Vec<Element>,
    late: Option<(usize, Cover)>,
}

impl Occlusion {
    pub(super) fn prepare(
        &mut self,
        items: &[DrawItem],
        size: vk::Extent2D,
    ) -> Option<Projection<'_>> {
        // A pan moves every projected item by the same integral offset. Keep
        // the negative part of the scene, so the same geometry can be reused
        // across cameras without relying on World coordinates or stable IDs.
        let [x, y] = items
            .iter()
            .fold([0f32; 2], |[x, y], item| {
                [x.min(item.rect[0]), y.min(item.rect[1])]
            })
            .map(|n| (n.floor() as i32).unsigned_abs());
        let view = Area([x, y, x + size.width, y + size.height]);
        let origin = [x, y];
        // Exclude one moving cover from the retained regions. Its position in
        // paint order determines which elements it may hide on this frame.
        self.late = None;
        let mut top = 0;
        let mut inputs = SmallVec::<[(usize, Area); 4]>::new();
        // A removed foreground element may expose any earlier slot.
        if items.len() < self.elements.len() {
            self.elements.clear();
        }
        self.elements.resize_with(items.len(), Element::default);
        let mut affected: Option<Area> = None;
        let mut until = 0;
        for (i, (entry, item)) in self.elements.iter_mut().zip(items).enumerate() {
            if let Content::Blur(_, radius) = item.content {
                inputs.extend(
                    item.coverage()
                        .filter_map(|r| outside(origin, blur_input(r, radius)))
                        .map(|area| (i, area)),
                );
            }
            let rect = outside(origin, item.bounds());
            let mut opaque = cover(item, origin);
            let mut covers_from = 0;
            if !opaque.is_empty() {
                if let Some((blur, _)) = inputs
                    .iter()
                    .rev()
                    .find(|(_, input)| opaque.iter().any(|area| input.intersects(*area)))
                {
                    covers_from = blur + 1;
                }
                top = i;
                let moving =
                    item.transition.is_some() || entry.rect.is_some() && rect != entry.rect;
                if moving && self.late.is_none() {
                    self.late = Some((i, std::mem::take(&mut opaque)));
                }
            }
            if entry.opaque != opaque || entry.covers_from != covers_from {
                // One conservative envelope also bounds invalidation on bulk
                // rearrangements. The visible pixels themselves stay precise.
                for area in [entry.rect, rect].into_iter().flatten() {
                    affected = Some(affected.map_or(area, |a| a.union(area)));
                }
                until = i;
                entry.opaque = opaque;
                entry.covers_from = covers_from;
            }
            if entry.rect != rect {
                entry.visible.take();
                entry.rect = rect;
            }
        }
        if let Some(area) = affected {
            for entry in &mut self.elements[..until] {
                if entry.rect.is_some_and(|r| r.intersects(area)) {
                    entry.visible.take();
                }
            }
        }
        // Nothing can be hidden above the top cover. In particular, do no
        // pairwise searches when every surface may be translucent.
        (top != 0).then_some(Projection {
            state: self,
            view,
            top,
        })
    }

    fn cover_above(&self, index: usize) -> Option<&Cover> {
        self.late
            .as_ref()
            .filter(|(i, _)| index < *i && self.elements[*i].covers_from <= index)
            .map(|(_, cover)| cover)
    }

    fn clip(&self, index: usize, area: Area, mut emit: impl FnMut(Area)) {
        let parts = self.parts(index);
        for part in parts.iter().filter_map(|r| r.intersection(area)) {
            if let Some(cover) = self.cover_above(index) {
                for fragment in expose(part, cover.iter().copied()).iter() {
                    emit(fragment);
                }
            } else {
                emit(part);
            }
        }
    }

    fn parts(&self, index: usize) -> &Region {
        let item = &self.elements[index];
        item.visible.get_or_init(|| {
            let front = self.elements[index + 1..]
                .iter()
                .rev()
                .filter(|s| s.covers_from <= index)
                .flat_map(|s| s.opaque.iter().copied());
            item.rect.map_or_else(Region::default, |a| expose(a, front))
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Projection<'a> {
    state: &'a Occlusion,
    view: Area,
    pub(super) top: usize,
}

impl<'a> Projection<'a> {
    // A partially covered fragment still needs its original scissor and UVs.
    pub(super) fn visible(self, index: usize) -> impl Iterator<Item = Area> + 'a {
        let [x, y, _, _] = self.view.0;
        let late = self.state.cover_above(index);
        self.state
            .parts(index)
            .iter()
            .filter_map(move |part| part.intersection(self.view))
            .filter(move |part| {
                !late
                    .is_some_and(|cover| cover.iter().any(|r| r.intersection(*part) == Some(*part)))
            })
            .map(move |Area([l, t, r, b])| Area([l - x, t - y, r - x, b - y]))
    }

    pub(super) fn clip(self, index: usize, Area([l, t, r, b]): Area, out: &mut Region) {
        let [x, y, _, _] = self.view.0;
        self.state.clip(
            index,
            Area([x + l, y + t, x + r, y + b]),
            |Area([l, t, r, b])| {
                out.include(Area([l - x, t - y, r - x, b - y]));
            },
        );
    }
}
