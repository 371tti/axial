use crate::damage::History;
use std::rc::Rc;

/// Only these values participate in projection and damage. The caller owns the pixels.
pub trait Image {
    fn size(&self) -> [u32; 2];
    fn is_opaque(&self) -> bool;
    fn history(&self) -> &History;
}

impl<T: Image> Image for Rc<T> {
    fn size(&self) -> [u32; 2] {
        (**self).size()
    }
    fn is_opaque(&self) -> bool {
        (**self).is_opaque()
    }
    fn history(&self) -> &History {
        (**self).history()
    }
}

#[derive(Clone, PartialEq)]
pub enum Content<T> {
    Solid([f32; 4]),
    Decoration(Decoration),
    Texture(T, f32),
    /// Disjoint rectangles sharing one snapshot, and the filter radius in pixels.
    Blur(Rc<[[f32; 4]]>, u16),
}

/// A finite transition between two linear, premultiplied guide colors.
/// Progress always runs forward. Amount may reverse from an interrupted value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decoration {
    pub base: [f32; 4],
    pub accent: [f32; 4],
    pub progress: f32,
    pub motion_progress: f32,
    pub amount: f32,
    pub active: bool,
}

impl Decoration {
    pub fn solid(color: [f32; 4]) -> Self {
        Self {
            base: color,
            accent: color,
            progress: 1.,
            motion_progress: 1.,
            amount: 1.,
            active: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ShaderId(usize);

impl ShaderId {
    pub const DEFAULT: Self = Self(0);

    pub fn index(self) -> usize {
        self.0
    }

    /// Zero-based index in the custom shader list.
    pub const fn custom(index: usize) -> Self {
        Self(index + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BezierSample {
    /// Parameter solving x(t) = elapsed / duration, shared by every vertex.
    pub t: f32,
    pub y: [f32; 2],
}

impl BezierSample {
    pub fn is_valid(self) -> bool {
        (0.0..=1.0).contains(&self.t) && self.y.into_iter().all(f32::is_finite)
    }

    /// Same polynomial as the shader, for input, culling and interrupted gestures.
    pub fn value(self) -> f32 {
        let t = self.t;
        let s = 1. - t;
        3. * s * t * (s * self.y[0] + t * self.y[1]) + t * t * t
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub from: [f32; 4],
    pub easing: BezierSample,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedClip<T = f32> {
    /// Shared clipping bounds in unrotated output pixels.
    pub frame: [T; 4],
    /// Screen radii in row order (top left, top right, bottom left, bottom right).
    pub corners: [f32; 4],
}

#[derive(Clone, PartialEq)]
pub struct DrawItem<T> {
    pub rect: [f32; 4],
    pub transition: Option<Transition>,
    pub uv: [[f32; 2]; 4],
    pub content: Content<T>,
    /// Guaranteed opaque parts of an alpha texture, in normalized quad coordinates.
    pub opaque: Option<Rc<[[f32; 4]]>>,
    pub clip: Option<RoundedClip>,
    pub shader: ShaderId,
    pub parameters: [f32; 4],
}

pub const FULL_UV: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];

impl<T: Image> DrawItem<T> {
    /// Crop in logical surface coordinates. Extend the last texel up to
    /// `end` without sampling outside a transformed wp_viewport source.
    pub fn crop(&mut self, first: [f64; 2], last: [f64; 2], end: [f64; 2]) {
        let Content::Texture(texture, _) = &self.content else {
            unreachable!("cannot crop a non-texture draw item to a surface viewport");
        };
        let [tl, tr, _, bl] = self.uv;
        let uv = |x: f64, y: f64| {
            [0, 1].map(|i| tl[i] + (tr[i] - tl[i]) * x as f32 + (bl[i] - tl[i]) * y as f32)
        };
        let a = uv(first[0], first[1]);
        let b = uv(last[0], last[1]);
        self.uv = [
            a,
            uv(end[0], first[1]),
            uv(end[0], end[1]),
            uv(first[0], end[1]),
        ];
        // Clamp to texel centers so linear filtering cannot bleed across the crop.
        for (i, n) in texture.size().into_iter().enumerate() {
            let inset = (0.5 / n as f32).min((b[i] - a[i]).abs() * 0.5);
            self.parameters[i] = a[i].min(b[i]) + inset;
            self.parameters[i + 2] = a[i].max(b[i]) - inset;
        }
    }

    pub fn new(rect: [f32; 4], content: Content<T>) -> Self {
        Self {
            rect,
            content,
            opaque: None,
            clip: None,
            uv: FULL_UV,
            transition: None,
            shader: ShaderId::DEFAULT,
            parameters: [0.; 4],
        }
    }
}
