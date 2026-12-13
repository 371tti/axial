use std::{error::Error, ffi::OsString};

pub use axial_wl::KeyboardConfig;

pub use axial_renderer::{PULSE_SHADER, ShaderId, ShaderSource};
pub use desktop::DesktopView;
pub use output::probe;
pub use runtime::{Options, run};

mod desktop;
mod draw;
mod input;
mod output;
mod runtime;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowId(u64);

impl WindowId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WindowView {
    pub id: WindowId,
    pub mapped: bool,
    pub size: Option<[u32; 2]>,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    WindowCreated(WindowId),
    WindowMapped(WindowId),
    WindowUnmapped(WindowId),
    WindowDestroyed(WindowId),
    ConfigureAck(WindowId),
    WindowMinimizeRequested(WindowId),
    WindowStateRequested {
        window: WindowId,
        maximized: Option<bool>,
        fullscreen: Option<bool>,
    },
    WindowMoveRequest {
        window: WindowId,
        button: u32,
        pointer: [f64; 2],
    },
    WindowResizeRequest {
        window: WindowId,
        button: u32,
        pointer: [f64; 2],
        edges: [i8; 2],
    },
    PointerMotion {
        /// Proposed screen position, clamped to the output.
        position: [f64; 2],
        /// Full relative motion before clamping, absent on absolute devices.
        delta: Option<[f64; 2]>,
        grabbed: bool,
    },
    PointerButton {
        button: u32,
        pressed: bool,
        window: Option<WindowId>,
        grabbed: bool,
    },
    PointerAxis {
        horizontal: f64,
        vertical: f64,
        grabbed: bool,
    },
    KeyboardKey {
        key: u32,
        pressed: bool,
        grabbed: bool,
    },
}

#[derive(Default)]
pub struct WmResponse {
    pub actions: Vec<Action>,
    pub input: InputDisposition,
}

pub enum Action {
    /// Executable and arguments, without an intermediate shell.
    Launch(Vec<OsString>),
    Focus(Option<WindowId>),
    Configure(WindowId, ConfigureRequest),
    Close(WindowId),
    Redraw,
}

#[derive(Default)]
pub struct ConfigureRequest {
    pub size: Option<[u32; 2]>,
    pub maximized: Option<bool>,
    pub fullscreen: Option<bool>,
    pub resizing: Option<bool>,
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
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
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
    pub fn screen_position(self, world: [i64; 2], fraction: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|i| {
            // Two valid world coordinates can be 2^64 - 1 apart.
            let delta = i128::from(world[i]) - i128::from(self.origin[i]);
            (delta as f64 + (fraction[i] - self.fractional_offset[i])) * self.scale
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

pub struct Layout {
    pub camera: Camera,
    pub items: Vec<LayoutItem>,
    pub next_frame: bool,
}

pub enum LayoutItem {
    Window(WindowPlacement),
    Rectangle(RectanglePlacement),
}

pub struct WindowPlacement {
    pub window: WindowId,
    pub origin: [i64; 2],
    /// Subpixel translation in world units while moving with a fractional camera.
    pub fractional_offset: [f64; 2],
    pub scale: f64,
    pub effect: Effect,
}

pub struct RectanglePlacement {
    pub rect: Rect,
    pub color: [f32; 4],
    pub effect: Effect,
}

pub trait WindowManager {
    fn update(&mut self, desktop: &DesktopView, event: Event) -> WmResponse;

    fn layout(&self, desktop: &DesktopView, now: std::time::Instant) -> Layout;

    fn shaders(&self) -> &[ShaderSource] {
        &[]
    }
}
