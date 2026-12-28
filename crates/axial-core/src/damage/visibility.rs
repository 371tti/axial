use super::{Area, Changes, DrawMask, Region, blur_input, bounds};
use crate::{Content, DrawItem, Image, ShaderId};
use smallvec::{SmallVec, smallvec};

// A rectangular window with rounded corners needs at most two strips.
// Opaque regions with holes can contribute more, never merge across a hole.
type Cover = SmallVec<[Area; 2]>;

fn cover(item: &DrawItem<impl Image>) -> Cover {
    let mut cover = Cover::new();
    if item.shader != ShaderId::DEFAULT {
        return cover;
    }
    const FULL: &[[f32; 4]] = &[[0., 0., 1., 1.]];
    let regions = match &item.content {
        Content::Solid(c) if c[3] == 1. => FULL,
        Content::Texture(t, 1.) if t.is_opaque() => FULL,
        Content::Texture(_, 1.) if let Some(parts) = &item.opaque => parts,
        _ => return cover,
    };
    let inside = |[x, y, w, h]: [f32; 4]| {
        Area::new([
            x.ceil() as u32,
            y.ceil() as u32,
            (x + w) as u32,
            (y + h) as u32,
        ])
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
    if regions != FULL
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
        let (left, top) = (x + l * w + dx, y + t * h + dy);
        let Some(part) = inside([left, top, rw * w - 2. * dx, rh * h - 2. * dy]) else {
            continue;
        };
        match strips {
            Some(pair) => cover.extend(
                pair.into_iter()
                    .flatten()
                    .filter_map(|s| s.intersection(part)),
            ),
            None => cover.push(part),
        }
    }
    cover
}

struct Quad {
    index: usize,
    rect: Area,
    opaque: Cover,
}

/// Frame-local, in paint order. Only the storage is reused across updates.
#[derive(Default)]
pub(super) struct Geometry {
    quads: Vec<Quad>,
    pub(super) top_cover: usize,
    pub(super) blurs: Vec<(Area, Area)>,
}

impl Geometry {
    pub(super) fn prepare(
        &mut self,
        items: &[DrawItem<impl Image>],
        size: [u32; 2],
        content: usize,
    ) {
        self.quads.clear();
        self.top_cover = 0;
        self.blurs.clear();
        // A conservative union is enough here. Extra protected pixels can only
        // reduce culling. Keep the exact fragments for blur propagation.
        let mut protected = Region::default();
        for (index, item) in items.iter().enumerate() {
            for r in item.coverage() {
                let Some(rect) = bounds(size, r) else {
                    continue;
                };
                let mut opaque = Cover::new();
                if let Content::Blur(_, radius) = item.content {
                    if let Some(input) = bounds(size, blur_input(r, radius)) {
                        self.blurs.push((input, rect));
                        protected.include(input);
                    }
                } else if (1..content).contains(&index) && !protected.intersects(rect) {
                    // Cursors are optional. A later cover must also preserve
                    // the background read by every earlier blur.
                    opaque = cover(item);
                    if !opaque.is_empty() {
                        self.top_cover = index;
                    }
                }
                self.quads.push(Quad {
                    index,
                    rect,
                    opaque,
                });
            }
        }
    }

    // Patches arrive in paint order. Sweep their bounding box once from the
    // front. Only the actual patches contribute pixels, never gaps between them.
    pub(super) fn visible_damage(&self, patches: &[(usize, Area)], damage: &mut Region) {
        let Some(extent) = patches.iter().map(|&(_, area)| area).reduce(Area::union) else {
            return;
        };
        let mut open = Region(smallvec![extent.0]);
        let mut quads = self.quads.iter().rev().peekable();
        let mut remaining = patches;
        while let Some((&(index, patch), earlier)) = remaining.split_last() {
            // Stop before the changed item. Its own opaque parts only hide
            // changes further back, including when it has several patches.
            while let Some(quad) = quads.next_if(|q| q.index > index) {
                for &cover in &quad.opaque {
                    if cover.intersects(extent) && !open.subtract(cover) && !earlier.is_empty() {
                        // Fragmentation anywhere in the box must not prevent
                        // culling smaller, unrelated edits. Split only the
                        // unprocessed prefix, preserving paint order.
                        let (back, front) = remaining.split_at(remaining.len() / 2);
                        self.visible_damage(front, damage);
                        self.visible_damage(back, damage);
                        return;
                    }
                }
                if open.0.is_empty() {
                    return;
                }
            }
            for visible in open.iter().filter_map(|area| area.intersection(patch)) {
                damage.include(visible);
            }
            remaining = earlier;
        }
    }
}

impl Changes<'_> {
    pub fn draw_masks(&self, redraw: &Region) -> SmallVec<[DrawMask; 64]> {
        if self.unbounded.is_some() {
            // No spatial assumption is valid for a nonlocal shader or transition.
            let all = redraw
                .iter()
                .enumerate()
                .fold(0, |mask, (bit, _)| mask | 1 << bit);
            return smallvec![all; self.item_count];
        }
        let mut masks = smallvec![0; self.item_count];
        for (bit, area) in redraw.iter().enumerate() {
            let mut open = Region(smallvec![area.0]);
            for quad in self.scene.geometry.quads.iter().rev() {
                if !quad.rect.intersects(area) || !open.intersects(quad.rect) {
                    continue;
                }
                masks[quad.index] |= 1 << bit;
                for &cover in &quad.opaque {
                    open.subtract(cover);
                }
                if open.0.is_empty() {
                    break;
                }
            }
        }
        masks
    }
}
