use axial_config::appearance::Appearance;
use axial_core::{
    Camera, Decoration, Effect, Event, InputDisposition, Outline, SurfaceBounds, WindowId,
    WindowPlacement,
};
use axial_management::Rect;
use std::ffi::OsString;

#[derive(Clone)]
pub struct WindowSnapshot<S> {
    pub geometry: SurfaceBounds,
    pub payload: S,
}

/// Borrowed for a single WM operation. Only the detached snapshot can outlive the view.
pub trait DesktopView {
    type Snapshot;
    fn output_size(&self) -> [u32; 2];
    fn viewport(&self) -> usize;
    fn seat(&self) -> usize;
    fn focused_window(&self) -> Option<WindowId>;
    fn can_focus(&self, id: WindowId) -> bool;
    fn can_restore_focus(&self, id: WindowId) -> bool;
    fn viewport_color(&self) -> [f32; 3];
    /// Consume the last placements of the window and its subsurfaces.
    fn take_window_snapshot(&self, id: WindowId) -> Option<WindowSnapshot<Self::Snapshot>>;
    fn management_window(&self, id: WindowId) -> Option<axial_management::Window>;
    fn other_viewports(&self) -> impl Iterator<Item = usize> + '_;
    fn mapped_windows(&self) -> impl Iterator<Item = (WindowId, SurfaceBounds)>;
    fn window_geometry(&self, id: WindowId) -> Option<SurfaceBounds>;
    fn is_mapped(&self, id: WindowId) -> bool;
    fn parent(&self, id: WindowId) -> Option<(WindowId, bool)>;
    fn size_limits(&self, id: WindowId) -> Option<axial_management::SizeLimits>;
    fn configured_size(&self, id: WindowId) -> Option<[u32; 2]>;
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
    Media(axial_config::Media),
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

pub struct Layout<S> {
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
    pub items: Vec<LayoutItem<S>>,
    pub next_frame: bool,
}

pub enum LayoutItem<S> {
    /// Screen-space guides never participate in hit testing.
    Guide {
        rect: [f64; 4],
        decoration: Decoration,
        effect: Effect,
    },
    Window(WindowPlacement),
    /// A detached surface tree. Never participates in input or frame callbacks.
    Snapshot(WindowPlacement, WindowSnapshot<S>),
}

pub trait WindowManager<S> {
    fn global_shortcuts(
        &self,
    ) -> &[(
        axial_config::bindings::Chord,
        axial_config::bindings::GlobalShortcut,
    )] {
        &[]
    }
    fn shortcut_modifiers(&self, _seat: usize) -> u8 {
        0
    }
    fn grid(&self) -> [u32; 2];
    /// Back-to-front placements with the minimized flag.
    fn placements(&self) -> impl Iterator<Item = (WindowId, Rect, bool)>;
    fn management_state(&self, desktop: &impl DesktopView) -> axial_management::State;
    fn apply_plan(
        &mut self,
        desktop: &impl DesktopView,
        plan: &axial_management::Plan,
    ) -> Result<WmResponse, String>;

    fn add_seat(&mut self);
    fn set_viewport(&mut self, id: usize, rect: axial_management::Rect);
    fn zoom_viewport(&mut self, id: usize, scale: f64);
    fn remove_viewport(&mut self, id: usize);
    fn initial_size(&self, _desktop: &impl DesktopView, _id: WindowId) -> Option<[u32; 2]> {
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

    fn update(&mut self, desktop: &impl DesktopView<Snapshot = S>, event: Event) -> WmResponse;

    /// Sample decoration targets after dispatch, before any consumer prepares a frame.
    fn sync_decorations(&mut self, _focused: &[(usize, WindowId)], _now: std::time::Instant) {}

    fn layout(
        &self,
        desktop: &impl DesktopView<Snapshot = S>,
        now: std::time::Instant,
    ) -> Layout<S>;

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
}
