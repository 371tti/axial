//! Bind a logical scene observation to a Vulkan target.
use super::{Composition, Content, DrawItem, RenderTarget, RenderTargetId, Renderer, Rotation};
use ash::vk;
use axial_core::damage::{Area, Changes, Region, ShaderEffect, blur_input, bounds};
use std::time::Instant;

#[derive(Clone, Copy)]
pub enum DrawMode {
    Normal,
    /// Compare diagnostic marks against the image currently on screen.
    Damage(RenderTargetId),
    /// Repaint every layer without relying on damage or occlusion.
    Full,
}

pub struct Frame<'a> {
    pub(super) id: RenderTargetId,
    pub(super) started: Option<Instant>,
    pub(super) items: &'a [DrawItem],
    pub(super) changes: Changes<'a>,
    pub mode: DrawMode,
}

impl Renderer {
    pub fn prepare<'a>(
        &self,
        source: &'a mut Composition,
        id: RenderTargetId,
        items: &'a [DrawItem],
        cursors: Option<usize>,
    ) -> Frame<'a> {
        let started = self.timing.map(|_| Instant::now());
        let changes = source.update(
            self.targets
                .get(&id)
                .unwrap_or_else(|| panic!("cannot prepare a frame for unregistered target {id:?}"))
                .logical_extent(),
            items,
            cursors,
            self.shader_epoch,
            |id| match self.pipelines.get(id.index()) {
                Some(p) if p.bounded && !p.uses_time => ShaderEffect::Static,
                Some(p) if p.bounded => ShaderEffect::Timed,
                _ => ShaderEffect::Unbounded,
            },
        );
        Frame {
            id,
            items,
            started,
            changes,
            mode: DrawMode::Normal,
        }
    }
}

pub(super) fn scissor(Area([l, t, r, b]): Area) -> vk::Rect2D {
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

impl RenderTarget {
    pub(super) fn bounds(&self, rect: [f32; 4]) -> Option<Area> {
        bounds(self.logical_extent(), rect).map(|area| self.rotate(area))
    }

    pub(super) fn backdrop_area(&self, item: &DrawItem, radius: u16, redraw: Area) -> Option<Area> {
        // An overshooting transition can leave the endpoint envelope.
        if item
            .transition
            .is_some_and(|t| !(0.0..=1.0).contains(&t.easing.value()))
        {
            return Some(redraw);
        }
        item.coverage()
            .filter_map(|r| self.bounds(blur_input(r, radius))?.intersection(redraw))
            .reduce(Area::union)
    }

    pub(super) fn rotate(&self, Area([x0, y0, x1, y1]): Area) -> Area {
        let vk::Extent3D { width, height, .. } = self.image.extent;
        Area(match self.rotation {
            Rotation::Normal => [x0, y0, x1, y1],
            Rotation::Clockwise => [width - y1, x0, width - y0, x1],
            Rotation::Half => [width - x1, height - y1, width - x0, height - y0],
            Rotation::Counterclockwise => [y0, height - x1, y1, height - x0],
        })
    }
}

impl Frame<'_> {
    pub fn changes(&self) -> &Changes<'_> {
        &self.changes
    }

    pub(super) fn redraw(
        &self,
        target: &RenderTarget,
        front: Option<&RenderTarget>,
        screenshot: bool,
    ) -> (Region, Vec<DrawItem>, Option<u64>) {
        let mut areas = self.changes.damage(target.revision());
        let missing = self.started.map(|_| areas.iter().map(Area::pixels).sum());
        self.changes.expand_blur(&mut areas);
        // Freeze the ordinary redraw before adding the cost of clearing old
        // marks. Screenshots reuse the displayed quads, not the copy's damage.
        let marks = match front {
            Some(front) if !screenshot => {
                Self::marks(self.changes.damage(front.revision()), &areas)
            }
            Some(front) => front.marks().to_vec(),
            _ => Vec::new(),
        };
        if !marks.is_empty() || !target.marks().is_empty() {
            // Rebuild the scene under old and new marks before blending.
            for item in marks.iter().chain(target.marks()) {
                if let Some(area) = bounds(target.logical_extent(), item.rect) {
                    areas.include(area);
                }
            }
            self.changes.expand_blur(&mut areas);
        }
        (areas, marks, missing)
    }

    #[cold]
    fn marks(changed: Region, redraw: &Region) -> Vec<DrawItem> {
        use super::{Decoration, RoundedClip};
        let mut overlay = Vec::with_capacity(changed.rects().len() + redraw.rects().len());
        for area in changed.iter() {
            overlay.push(DrawItem::new(
                area.quad(),
                Content::Solid([0., 0.05, 0.18, 0.18]),
            ));
        }
        for area in redraw.iter() {
            let frame = area.quad();
            let border = Content::Decoration(Decoration::solid([1., 0.24, 0., 1.]));
            let mut item = DrawItem::new(frame, border);
            item.clip = Some(RoundedClip {
                frame,
                corners: [0.; 4],
            });
            overlay.push(item);
        }
        overlay
    }
}
