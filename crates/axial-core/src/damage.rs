//! Source history and logical, half-open damage. Consumers keep their own
//! last successful revision. Evaluation never marks a destination as current.
mod history;
mod layer;
mod region;
mod visibility;

use crate::{DrawItem, Image, ShaderId};
pub use history::History;
use layer::Placement;
pub use region::{Area, COPY_RECTS, Region, bounds};
use visibility::Geometry;

pub type DrawMask = u32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShaderEffect {
    Static,
    Timed,
    Unbounded,
}

#[derive(Clone, Copy, Debug)]
pub enum Unbounded {
    Shader,
    Transition,
}

/// Only comparable within the history that issued it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Revision {
    content: u64,
    cursor: Option<u64>,
}

#[derive(Default)]
struct Layer {
    snapshot: Vec<Placement>,
    history: History,
}

/// One logical scene, shared by the scanout and capture images of this source.
#[derive(Default)]
pub struct Composition {
    geometry: Geometry,
    content: Layer,
    cursors: Layer,
    // Only bounded scenes with the same extent and pipelines can share history.
    basis: Option<([u32; 2], u64)>,
}

/// A single observation for all consumers. Borrows the scene, never the images.
pub struct Changes<'a> {
    item_count: usize,
    scene: &'a Composition,
    // A cursor-free capture borrows the same history but omits its cursor layer.
    include_cursors: bool,
    extent: [u32; 2],
    unbounded: Option<Unbounded>,
    damage_rects: usize,
}

impl Composition {
    pub fn matches(
        &self,
        items: &[DrawItem<impl Image>],
        cursors: Option<usize>,
        overlay: bool,
    ) -> bool {
        let (content, tail) = items.split_at(cursors.unwrap_or(items.len()));
        self.content.matches(content, overlay)
            && (cursors.is_none() || self.cursors.matches(tail, false))
    }

    /// Advance the source, retaining no images. A cursor-free observation
    /// leaves the most recent cursor layer intact for other consumers.
    pub fn update(
        &mut self,
        extent: [u32; 2],
        items: &[DrawItem<impl Image>],
        cursors: Option<usize>,
        epoch: u64,
        shader: impl Fn(ShaderId) -> ShaderEffect + Copy,
    ) -> Changes<'_> {
        let unbounded = items.iter().find_map(|item| {
            if shader(item.shader) == ShaderEffect::Unbounded {
                Some(Unbounded::Shader)
            } else if item
                .transition
                .is_some_and(|t| t.easing.y.iter().any(|y| !(0.0..=1.).contains(y)))
            {
                Some(Unbounded::Transition)
            } else {
                None
            }
        });
        let (content, tail) = items.split_at(cursors.unwrap_or(items.len()));
        let basis = (extent, epoch);
        let reset = unbounded.is_some() || self.basis != Some(basis);
        self.basis = unbounded.is_none().then_some(basis);
        self.geometry.prepare(items, extent, content.len());
        let mut damage_rects = self
            .content
            .update(content, extent, shader, &self.geometry, reset);
        if reset || cursors.is_some() {
            damage_rects += self
                .cursors
                .update(tail, extent, shader, &Geometry::default(), reset);
        }
        Changes {
            item_count: items.len(),
            scene: self,
            include_cursors: cursors.is_some(),
            extent,
            unbounded,
            damage_rects,
        }
    }
}

pub fn blur_scale(radius: u16) -> u32 {
    u32::from(radius).div_ceil(4).next_power_of_two()
}

pub fn blur_input([x, y, w, h]: [f32; 4], radius: u16) -> [f32; 4] {
    // The last nonzero tap is floor(radius / scale) cells away.
    // Upsampling reaches another half cell, then include the entire box.
    let scale = blur_scale(radius);
    let r = (u32::from(radius) / scale * scale + scale / 2 + scale - 1) as f32;
    [x - r, y - r, w + 2. * r, h + 2. * r]
}

impl Changes<'_> {
    pub fn revision(&self) -> Revision {
        Revision {
            content: self.scene.content.history.revision,
            cursor: self
                .include_cursors
                .then_some(self.scene.cursors.history.revision),
        }
    }

    pub fn unbounded(&self) -> Option<Unbounded> {
        self.unbounded
    }

    pub fn damage_rects(&self) -> usize {
        self.damage_rects
    }

    pub fn damage(&self, previous: Option<Revision>) -> Region {
        previous
            .and_then(|from| self.since(from))
            .unwrap_or_else(|| Region::full(self.extent))
    }

    fn since(&self, from: Revision) -> Option<Region> {
        let content = self.scene.content.history.since(from.content)?;
        let cursor = &self.scene.cursors.history;
        let mut regions = content.chain(cursor.since(from.cursor.unwrap_or(cursor.revision))?);
        let mut areas = regions.next().cloned().unwrap_or_default();
        for area in regions.flat_map(Region::iter) {
            areas.include(area);
        }
        // Switching cursor mode paints or erases its current footprint.
        if from.cursor.is_some() != self.include_cursors {
            for item in &self.scene.cursors.snapshot {
                if let Some(area) = bounds(self.extent, item.bounds()) {
                    areas.include(area);
                }
            }
        }
        Some(areas)
    }

    pub fn expand_blur(&self, areas: &mut Region) {
        if areas.0.is_empty() {
            return;
        }
        // A redraw reconstructs the entire input of each intersecting blur.
        // Expanded areas can also touch blurs lower in the paint order.
        let mut pending: smallvec::SmallVec<[Area; 8]> = self
            .scene
            .geometry
            .blurs
            .iter()
            .map(|&(input, _)| input)
            .collect();
        while !pending.is_empty() {
            let n = pending.len();
            pending.retain(|input| {
                if !areas.intersects(*input) {
                    return true;
                }
                // Each input must fit in one scissor, even where inputs overlap.
                areas.include_up_to(*input, DrawMask::BITS as usize, false);
                false
            });
            if n == pending.len() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests;
