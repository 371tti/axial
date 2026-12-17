use std::rc::{Rc, Weak};

use ash::vk;

use super::{Content, DrawItem, RenderTarget, Rotation, ShaderId, Texture, Transition};

// An attachment has a fresh Texture even when its DMA-BUF allocation is reused.
// A snapshot must never extend the client's buffer lease.
#[derive(Default)]
pub struct DrawSnapshot(Vec<Placement>);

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
    Texture(Weak<Texture>, f32),
    Blur(Vec<[f32; 4]>),
}

impl Placement {
    fn matches(&self, item: &DrawItem) -> bool {
        self.rect == item.rect
            && self.uv == item.uv
            && self.transition == item.transition
            && self.shader == item.shader
            && self.parameters == item.parameters
            && match (&self.content, &item.content) {
                (Material::Solid(a), Content::Solid(b)) => a == b,
                (Material::Texture(old, a), Content::Texture(t, b)) => {
                    old.as_ptr() == Rc::as_ptr(t) && a == b
                }
                (Material::Blur(a), Content::Blur(b)) => a == b,
                _ => false,
            }
    }
}

impl DrawSnapshot {
    pub fn matches(&self, items: &[DrawItem]) -> bool {
        self.0.len() == items.len() && self.0.iter().zip(items).all(|(a, b)| a.matches(b))
    }

    pub fn remember(&mut self, items: &[DrawItem]) {
        self.0.clear();
        self.0.extend(items.iter().map(|item| Placement {
            rect: item.rect,
            uv: item.uv,
            transition: item.transition,
            shader: item.shader,
            parameters: item.parameters,
            content: match &item.content {
                Content::Solid(c) => Material::Solid(*c),
                Content::Texture(t, a) => Material::Texture(Rc::downgrade(t), *a),
                Content::Blur(regions) => Material::Blur(regions.clone()),
            },
        }));
    }
}

impl RenderTarget {
    // Diff against this image's contents. Other buffers can have different ages.
    pub(super) fn damage(&self, items: &[DrawItem], local: bool) -> Option<vk::Rect2D> {
        let vk::Extent3D { width, height, .. } = self.image.extent;
        let Some(previous) = self.previous.as_ref().filter(|_| local) else {
            return Some(vk::Rect2D::default().extent(vk::Extent2D { width, height }));
        };
        let old = &previous.0;
        let mut left = width;
        let mut top = height;
        let mut right = 0;
        let mut bottom = 0;
        let mut include = |[x, y, w, h]: [f32; 4]| {
            let size = self.logical_extent();
            let x0 = (x.floor() as u32).min(size.width);
            let x1 = ((x + w).ceil() as u32).min(size.width);
            let y0 = (y.floor() as u32).min(size.height);
            let y1 = ((y + h).ceil() as u32).min(size.height);
            if x0 >= x1 || y0 >= y1 {
                return;
            }
            let [l, t, r, b] = match self.rotation {
                Rotation::Normal => [x0, y0, x1, y1],
                Rotation::Clockwise => [width - y1, x0, width - y0, x1],
                Rotation::Half => [width - x1, height - y1, width - x0, height - y0],
                Rotation::Counterclockwise => [y0, height - x1, y1, height - x0],
            };
            left = left.min(l);
            top = top.min(t);
            right = right.max(r);
            bottom = bottom.max(b);
        };
        // Positional comparison includes reordered layers. A common suffix
        // (typically the cursor) stays unchanged across insertions and removals.
        let suffix = old
            .iter()
            .rev()
            .zip(items.iter().rev())
            .take_while(|(a, b)| a.matches(b))
            .count();
        for i in 0..old.len().max(items.len()) - suffix {
            let a = old[..old.len() - suffix].get(i);
            let b = items[..items.len() - suffix].get(i);
            if a.zip(b).is_some_and(|(a, b)| a.matches(b)) {
                continue;
            }
            if let Some(a) = a {
                include(a.rect);
            }
            if let Some(b) = b {
                include(b.rect);
            }
        }
        (right > left && bottom > top).then(|| vk::Rect2D {
            offset: vk::Offset2D {
                x: left as i32,
                y: top as i32,
            },
            extent: vk::Extent2D {
                width: right - left,
                height: bottom - top,
            },
        })
    }
}
