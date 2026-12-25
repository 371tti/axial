use std::{error::Error, ffi::OsString};

pub use axial_wl::{Connector, Decorations, KeyboardConfig, ToplevelRequest};
pub use smithay::utils::Transform as OutputTransform;

pub use axial_renderer::{
    BezierSample, Decoration, FADE_SHADER, GRID_SHADER, ShaderId, ShaderSource,
};
pub use desktop::{DesktopView, WindowSnapshot};
pub use input::vt_number;
pub use output::{GpuChoice, OutputConfig, gpu_choices, list_gpus, probe};
pub use runtime::{Appearance, LiveSettings, Options, Reload, run};

mod desktop;
mod draw;
pub use draw::SurfaceBounds;
mod input;
mod output;
mod physical;
pub use physical::{InputDevice, PhysicalSeat, input_devices, validate_physical_seats};
mod runtime;
mod stats;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowId(u64);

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

#[derive(Default)]
pub struct WmResponse {
    /// Placement changes coalesce, while protocol requests retain their order.
    pub redraw: bool,
    pub actions: Vec<Action>,
    pub input: InputDisposition,
}

pub enum Action {
    /// Executable and arguments, without an intermediate shell.
    Launch(Vec<OsString>),
    Management(String),
    NextSeat(u32),
    Screenshot(Vec<OsString>),
    Focus(Option<WindowId>),
    Minimized(WindowId, bool),
    Configure(WindowId, ConfigureRequest),
    Close(WindowId, axial_management::CloseMode),
    HoldClose(WindowId),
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

pub struct Layout {
    /// Unit-scale bounds before any temporary camera zoom.
    pub normal: Camera,
    /// Show screen-space overview guides through the render camera.
    pub overview: bool,
    pub overview_border: Outline,
    /// Solid backing below all shell layers. None uses the renderer clear.
    pub background: Option<[f32; 4]>,
    /// Destination projection for input.
    pub camera: Camera,
    /// Projection sampled at the frame timestamp.
    pub render_camera: Camera,
    pub items: Vec<LayoutItem>,
    pub next_frame: bool,
}

pub enum LayoutItem {
    /// Screen-space guides never participate in hit testing.
    Guide {
        rect: [f64; 4],
        decoration: Decoration,
        effect: Effect,
    },
    Window(WindowPlacement),
    /// A detached surface tree. Never participates in input or frame callbacks.
    Snapshot(WindowPlacement, WindowSnapshot),
    Rectangle(RectanglePlacement),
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

pub struct RectanglePlacement {
    pub rect: axial_management::Rect,
    pub color: [f32; 4],
    pub effect: Effect,
}

pub trait WindowManager {
    fn window_list(&self, _desktop: &DesktopView) -> axial_management::control::Windows {
        unreachable!("only managers supporting control provide window lists")
    }
    fn management_state(&self, _desktop: &DesktopView) -> axial_management::State {
        unreachable!("only managers issuing Action::Management provide snapshots")
    }
    fn execute_command(
        &mut self,
        _desktop: &DesktopView,
        _state: &axial_management::State,
        _command: &str,
        _preview: Option<u64>,
    ) -> std::result::Result<(axial_management::Plan, WmResponse), String> {
        unreachable!("only managers issuing Action::Management execute commands")
    }

    fn add_seat(&mut self);
    fn set_viewport(&mut self, id: usize, rect: axial_management::Rect);
    fn zoom_viewport(&mut self, id: usize, scale: f64);
    fn remove_viewport(&mut self, id: usize);
    fn initial_size(&self, _desktop: &DesktopView, _id: WindowId) -> Option<[u32; 2]> {
        None
    }

    fn viewport(&self, id: usize) -> axial_management::Rect;
    fn camera(&self, id: usize) -> Camera;
    /// Sample a peer's projection and report whether its motion can affect the observer.
    fn render_camera(
        &self,
        id: usize,
        now: std::time::Instant,
        observer: Camera,
        size: [u32; 2],
    ) -> (Camera, bool);
    fn can_switch_viewport(&self, seat: usize) -> bool;

    fn update(&mut self, desktop: &DesktopView, event: Event) -> WmResponse;

    /// Sample decoration targets after dispatch, before any consumer prepares a frame.
    fn sync_decorations(&mut self, _focused: &[(usize, WindowId)], _now: std::time::Instant) {}

    fn layout(&self, desktop: &DesktopView, now: std::time::Instant) -> Layout;

    /// Drop expired visuals even if no output is currently requesting frames.
    fn expire_animations(&mut self, _now: std::time::Instant) -> Option<std::time::Instant> {
        None
    }

    fn follows_appearance(&self) -> bool {
        false
    }

    fn appearance_changed(&mut self, _settings: Appearance) {}

    fn label_style(&self) -> (&str, axial_management::Palette) {
        ("Sans", self.palette().unwrap_or_default())
    }

    fn palette(&self) -> Option<axial_management::Palette> {
        None
    }

    fn shaders(&self) -> &[ShaderSource] {
        &[]
    }
}
