use crate::{BezierSample, Decoration, ShaderId};

#[derive(Clone, Copy, Debug)]
pub enum ToplevelRequest {
    Close,
    Resize([u32; 2]),
    Minimized(bool),
    Maximized(bool),
    Fullscreen(bool),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowId(pub u64);

impl WindowId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    WindowCreated(WindowId),
    WindowMapped(WindowId),
    WindowUnmapped(WindowId),
    WindowDestroyed(WindowId),
    FocusLost,
    WindowActivateRequested(WindowId),
    WindowRequest(WindowId, ToplevelRequest),
    WindowDragRequest {
        window: WindowId,
        button: u32,
        pointer: [f64; 2],
        /// None moves the window. Resize edges point along the World axes.
        edges: Option<[i8; 2]>,
    },
    /// Align a window-local point with a screen position during an external grab.
    WindowMoveTo {
        window: WindowId,
        position: [f64; 2],
        offset: [i32; 2],
    },
    PointerMotion {
        /// Proposed screen position, clamped to the output.
        position: [f64; 2],
        /// Full relative motion before clamping, absent on absolute devices.
        delta: Option<[f64; 2]>,
        grabbed: bool,
    },
    PointerButtonPress {
        button: u32,
        window: Option<WindowId>,
        grabbed: bool,
    },
    /// Delivered after the client has received the matching release.
    PointerButtonRelease {
        button: u32,
        last: bool,
    },
    PointerCancel,
    PointerAxis {
        horizontal: f64,
        vertical: f64,
        grabbed: bool,
    },
    KeyboardKey {
        repeat: bool,
        key: u32,
        pressed: bool,
        grabbed: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum InputDisposition {
    #[default]
    Forward,
    Consume,
    /// Keep an ordinary key press pending until it is released or a chord is resolved.
    DeferKey,
    /// Consume this press together with its deferred prefix.
    ConsumeChord,
    /// Consume a WM shortcut and repeat it while held.
    Repeat,
    /// Repeat only the last pressed direction on this axis.
    RepeatDirection(usize),
    /// End the directional gesture without changing press/release routing.
    EndDirections,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Top-left World coordinate of the projection. World +Y points up.
    pub origin: [i64; 2],
    pub fractional_offset: [f64; 2],
    pub scale: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            origin: [0; 2],
            fractional_offset: [0.; 2],
            scale: 1.,
        }
    }
}

impl Camera {
    /// Project another viewport into this camera, including its subpixel origin.
    pub fn viewport_rect(self, source: Self, size: [u32; 2]) -> [f64; 4] {
        let [x, y] = self.screen_position(source.origin, source.fractional_offset);
        let [w, h] = size.map(|n| f64::from(n) * self.scale / source.scale);
        [x, y, w, h]
    }

    pub fn screen_position(self, world: [i64; 2], fraction: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|i| {
            // Two valid world coordinates can be 2^64 - 1 apart.
            let delta = i128::from(world[i]) - i128::from(self.origin[i]);
            let distance = (delta as f64 + (fraction[i] - self.fractional_offset[i])) * self.scale;
            if i == 0 { distance } else { -distance }
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Effect {
    pub shader: ShaderId,
    pub parameters: [f32; 4],
    /// Maximum displacement in local pixels. Unknown bounds disable visual culling.
    pub visual_outset: Option<f64>,
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            shader: ShaderId::DEFAULT,
            parameters: [0.0; 4],
            visual_outset: Some(0.0),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Outline {
    pub decoration: Decoration,
    pub shader: ShaderId,
}

impl Outline {
    /// Custom decorations get one continuous coordinate system. For a solid
    /// border, skip the interior and avoid double blending at the corners.
    pub fn rectangles(self, rect: [f64; 4], radius: f32) -> impl Iterator<Item = [f64; 4]> {
        let [x, y, w, h] = rect;
        // A curved segment can extend further inwards than the 2 px stroke.
        let line = f64::from(radius.max(2.)).min(w / 2.).min(h / 2.);
        let edges = [
            [x, y, w, line],
            [x, y + h - line, w, line],
            [x, y + line, line, h - 2. * line],
            [x + w - line, y + line, line, h - 2. * line],
        ];
        let (rects, count) = if self.shader == ShaderId::DEFAULT {
            (edges, 4)
        } else {
            ([rect; 4], 1)
        };
        rects.into_iter().take(count).filter(|r| r[3] > 0.)
    }
}

/// Input uses the destination even when the visible outline is in flight.
/// Row order: top left, top right, bottom left, bottom right.
#[derive(Default)]
pub struct Corners {
    pub target: [u8; 4],
    pub animated: Option<[f32; 4]>,
}

pub struct WindowPlacement {
    /// Committed bounds sampled alongside the layout, before WM scaling.
    pub geometry: SurfaceBounds,
    pub window: WindowId,
    /// A fading window may remain visible after it stops accepting new input.
    pub accepts_input: bool,
    /// Scale the surface tree with the frame (e.g. opening and closing).
    /// Otherwise keep its logical pixel size while the frame resizes.
    pub scale_to_fit: bool,
    /// Screen-space outline below popups, in linear premultiplied RGBA.
    pub outline: Option<Outline>,
    pub corners: Corners,
    pub origin: [i64; 2],
    /// Subpixel translation in world units while moving with a fractional camera.
    pub fractional_offset: [f64; 2],
    /// Destination of the committed XDG window geometry, in world units.
    pub size: [f64; 2],
    pub transition: Option<WindowTransition>,
    pub effect: Effect,
}

impl WindowPlacement {
    pub fn target_rect(&self, camera: Camera) -> [f64; 4] {
        let [x, y] = camera.screen_position(self.origin, self.fractional_offset);
        let [w, h] = self.size.map(|n| n * camera.scale);
        [x, y, w, h]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WindowTransition {
    /// Initial screen-space window geometry, independent of later buffer commits.
    pub from: [f64; 4],
    pub easing: BezierSample,
}

impl WindowTransition {
    pub fn sample(self, to: [f64; 4]) -> [f64; 4] {
        let t = f64::from(self.easing.value());
        if t == 1. {
            return to;
        }
        std::array::from_fn(|i| self.from[i] + (to[i] - self.from[i]) * t)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceBounds {
    pub clipped: bool,
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

impl SurfaceBounds {
    // Subsurface bounds can span more than the xdg_toplevel size range.
    pub fn size(self) -> [u32; 2] {
        [self.x1 - self.x0, self.y1 - self.y0].map(|n| n.min(i64::from(i32::MAX)) as u32)
    }
}
