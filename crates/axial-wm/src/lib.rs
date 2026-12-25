mod animation;
mod appearance;
mod bindings;
pub mod command;
mod geometry;
mod keys;
mod placement;
use placement::{Activation, Window};
mod media;
mod navigation;

pub use axial_management::{InitialPosition, Length};
use axial_management::{PlanKind, Rect, WindowAction, WindowChange};
use bindings::{Bindings, Command, Mode};
use geometry::{GridMotion, Resize, Viewport};
use std::collections::{BTreeMap, HashMap};
use std::{ffi::OsString, time::Instant};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Event, FADE_SHADER, GRID_SHADER,
    InputDisposition, Layout, LayoutItem, ShaderId, ShaderSource, ToplevelRequest, WindowId,
    WindowManager, WmResponse,
};

pub const DEFAULT_CORNER_RADIUS: u8 = 10;
pub const DEFAULT_GRID: [u32; 2] = [120, 135];
const LEFT: u32 = 0x110;

pub use animation::AnimationConfig;
pub use appearance::{DEFAULT_UNFOCUSED_BORDER_COLOR, desktop_palette, fixed_palette};
use axial_management::Palette;
pub use bindings::{KeyAction, Shortcuts};
pub use media::Media;

/// Only client-initiated XDG moves/resizes depend on a button grab.
#[derive(Clone, Copy)]
struct ClientDrag {
    button: u32,
    last: [f64; 2],
}

#[derive(Default)]
struct Gesture {
    drag: Option<ClientDrag>,
    motion: GridMotion,
    target: Option<WindowId>,
    resize: Option<Resize>,
}

impl Gesture {
    fn resizing(&self) -> Option<WindowId> {
        let resize = self.resize.as_ref()?;
        (self.drag.is_some() || resize.active).then_some(self.target?)
    }
}

#[derive(serde::Serialize, Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShaderConfig {
    pub window_border: Option<std::path::PathBuf>,
    pub viewport_border: Option<std::path::PathBuf>,
    pub grid: Option<std::path::PathBuf>,
}

pub struct AxialWm {
    pub ui_style: axial_management::UiStyle,
    shaders: Vec<ShaderSource>,
    window_border: ShaderId,
    unfocused_border: Option<[f32; 4]>,
    corner_radius: u8,
    focus: HashMap<(usize, WindowId), animation::Focus>,
    fixed: Option<appearance::Theme>,
    relative: bool,
    theme: Option<appearance::Theme>,
    viewport_border: ShaderId,
    // Placement and stacking order (back to front) have one owner.
    windows: Vec<Window>,
    closing: Vec<animation::Closing>,
    views: BTreeMap<usize, Viewport>,
    animation: AnimationConfig,
    seats: Vec<Interaction>,
    terminal: Vec<OsString>,
    media: media::MediaControls,
    grid: [u32; 2],
    initial_size: [Length; 2],
    initial_position: InitialPosition,
}

struct Interaction {
    bindings: Bindings,
    mod_view: Option<usize>,
    gesture: Gesture,
    pending_reveal: Option<WindowId>,
    key_edges: std::collections::HashMap<WindowId, [i8; 2]>,
}

impl Interaction {
    fn new(bindings: Bindings) -> Self {
        Self {
            bindings,
            mod_view: None,
            gesture: Gesture::default(),
            pending_reveal: None,
            key_edges: Default::default(),
        }
    }
    fn forget_window(&mut self, id: WindowId) {
        self.key_edges.remove(&id);
        if self.gesture.target == Some(id) {
            self.gesture = Gesture::default();
        }
        if self.pending_reveal == Some(id) {
            self.pending_reveal = None;
        }
    }
}

impl AxialWm {
    fn zoom_by(&mut self, desktop: &DesktopView, steps: f64, out: &mut WmResponse) {
        if self.seats[desktop.seat].gesture.drag.is_some() || steps == 0. {
            return;
        }
        let current = self.views[&desktop.viewport].scale;
        let scale = (current * (steps * 0.15).exp()).clamp(0.05, 20.);
        if scale != current {
            self.start_view(desktop, out).scale = scale;
        }
    }

    pub fn new(
        shortcuts: Shortcuts,
        grid: [u32; 2],
        initial_size: [Length; 2],
        initial_position: InitialPosition,
        terminal: Vec<String>,
        animation: AnimationConfig,
        config: ShaderConfig,
    ) -> Result<Self, String> {
        let bindings = Self::validate(shortcuts, grid, &terminal, animation)?;
        let compile = |path: std::path::PathBuf| {
            ShaderSource::decoration(&path).map_err(|e| format!("{}: {e}", path.display()))
        };
        let grid_shader = config.grid.map(compile).transpose()?.unwrap_or(GRID_SHADER);
        let mut shaders = vec![FADE_SHADER, grid_shader];
        let mut border = |path| -> Result<ShaderId, String> {
            let Some(path) = path else {
                return Ok(ShaderId::DEFAULT);
            };
            let id = ShaderId::custom(shaders.len());
            shaders.push(compile(path)?);
            Ok(id)
        };
        Ok(Self {
            window_border: border(config.window_border)?,
            corner_radius: DEFAULT_CORNER_RADIUS,
            unfocused_border: Some(appearance::border_color(DEFAULT_UNFOCUSED_BORDER_COLOR)),
            focus: HashMap::new(),
            ui_style: Default::default(),
            relative: false,
            fixed: None,
            theme: None,
            viewport_border: border(config.viewport_border)?,
            shaders,
            windows: Vec::new(),
            closing: Vec::new(),
            views: BTreeMap::new(),
            animation,
            seats: vec![Interaction::new(bindings)],
            media: Default::default(),
            terminal: terminal.into_iter().map(Into::into).collect(),
            grid,
            initial_size,
            initial_position,
        })
    }

    pub fn set_theme(
        &mut self,
        relative: bool,
        accent: Option<[f64; 3]>,
        unfocused_border_color: Option<[f64; 3]>,
        corner_radius: u8,
    ) {
        self.corner_radius = corner_radius;
        self.relative = relative;
        self.fixed = appearance::Theme::fixed(accent);
        self.unfocused_border = unfocused_border_color.map(appearance::border_color);
    }

    fn theme(&self) -> Option<&appearance::Theme> {
        if self.relative {
            self.theme.as_ref()
        } else {
            self.fixed.as_ref()
        }
    }

    fn accent(&self) -> Option<[f32; 3]> {
        self.theme().map(|theme| theme.accent)
    }

    fn validate(
        shortcuts: Shortcuts,
        grid: [u32; 2],
        terminal: &[String],
        animation: AnimationConfig,
    ) -> Result<Bindings, String> {
        animation.validate()?;
        if !grid.iter().all(|&n| n > 0 && n <= i32::MAX as u32) {
            return Err("grid needs two positive dimensions no greater than 2147483647".into());
        }
        if terminal.first().is_none_or(|arg| arg.trim().is_empty())
            || terminal.iter().any(|arg| arg.contains('\0'))
        {
            return Err("terminal needs an executable followed by optional arguments".into());
        }
        Bindings::new(shortcuts)
    }

    /// The runtime waits for all seats to release their keys and buttons.
    pub fn reconfigure(&mut self, next: Self) {
        self.initial_size = next.initial_size;
        self.initial_position = next.initial_position;
        for seat in &mut self.seats {
            seat.bindings = next.seats[0].bindings.clone();
        }
        self.shaders = next.shaders;
        self.window_border = next.window_border;
        self.corner_radius = next.corner_radius;
        self.unfocused_border = next.unfocused_border;
        self.viewport_border = next.viewport_border;
        self.relative = next.relative;
        self.fixed = next.fixed;
        self.terminal = next.terminal;
        let animation = next.animation;
        if self.animation != animation {
            // Never reinterpret old transitions with a new duration or curve.
            self.closing.clear();
            self.focus.retain(|_, state| state.finish());
            for window in &mut self.windows {
                window.motion = None;
                window.corners.clear();
            }
            for view in self.views.values_mut() {
                view.motion = None;
            }
            self.animation = animation;
        }
    }

    fn custom(&mut self, action: KeyAction, out: &mut WmResponse) {
        match action {
            KeyAction::Media(key) => self.media.send(key),
            KeyAction::Launch(argv) => out
                .actions
                .push(Action::Launch(argv.into_iter().map(Into::into).collect())),
        }
    }

    fn start_drag(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        button: u32,
        pointer: [f64; 2],
        edges: Option<[i8; 2]>,
        out: &mut WmResponse,
    ) {
        if self.seats[desktop.seat].gesture.drag.is_some() {
            return;
        }
        let window = self.window(id);
        if window.minimized || (edges.is_some() && !window.normal()) {
            return;
        }
        self.finish(desktop, out);
        let gesture = &mut self.seats[desktop.seat].gesture;
        gesture.target = Some(id);
        gesture.drag = Some(ClientDrag {
            button,
            last: pointer,
        });
        gesture.resize = edges.map(Resize::new);
        if edges.is_some() {
            out.actions.push(self.window(id).configure(resizing(true)));
        }
        self.activate(id, desktop, Activation::Pointer, out);
    }

    fn finish(&mut self, desktop: &DesktopView<'_>, out: &mut WmResponse) {
        let gesture = std::mem::take(&mut self.seats[desktop.seat].gesture);
        if let Some(id) = gesture.resizing()
            && !self.seats.iter().any(|s| s.gesture.resizing() == Some(id))
            && desktop.is_mapped(id)
        {
            out.actions.push(self.window(id).configure(resizing(false)));
        }
    }

    fn resize_motion(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        delta: [f64; 2],
        out: &mut WmResponse,
    ) {
        let window = self.window(id);
        if !window.normal() {
            return;
        }
        let rect = window.rect;
        let gesture = &mut self.seats[desktop.seat].gesture;
        gesture.target = Some(id);
        let state = gesture.resize.get_or_insert_default();
        let next = state.motion(
            rect,
            delta,
            self.grid,
            desktop
                .size_limits(id)
                .expect("resize target belongs to the desktop"),
            gesture.drag.is_none(),
        );
        if next != rect {
            self.place(id, next, resizing(true), out);
        }
    }

    fn relative_motion(
        &mut self,
        mode: Mode,
        desktop: &DesktopView<'_>,
        delta: [f64; 2],
        out: &mut WmResponse,
    ) {
        if delta == [0.; 2] {
            return;
        }
        let delta = [delta[0], -delta[1]].map(|d| d / self.views[&desktop.viewport].scale);
        let focused = desktop.focused_window;
        if mode != Mode::Resize {
            let movement = self.seats[desktop.seat]
                .gesture
                .motion
                .advance(delta, self.grid);
            self.move_view(
                desktop,
                movement,
                focused.filter(|_| matches!(mode, Mode::Carry | Mode::CarryResize)),
                out,
            );
        }
        if matches!(mode, Mode::Resize | Mode::CarryResize)
            && let Some(id) = focused
        {
            self.resize_motion(desktop, id, delta, out);
        }
    }
}

fn resizing(active: bool) -> ConfigureRequest {
    ConfigureRequest {
        resizing: Some(active),
        ..Default::default()
    }
}

impl WindowManager for AxialWm {
    fn follows_appearance(&self) -> bool {
        self.relative
    }

    fn appearance_changed(&mut self, settings: axial_core::Appearance) {
        self.theme = appearance::Theme::from_settings(settings);
    }

    fn initial_size(&self, desktop: &DesktopView, id: WindowId) -> Option<[u32; 2]> {
        let limits = desktop.size_limits(id)?;
        Some(geometry::initial_size(
            self.viewport(desktop.viewport),
            limits.min,
            limits,
            self.grid,
            self.initial_size,
        ))
    }

    fn label_style(&self) -> (&str, Palette) {
        (&self.ui_style.font, self.ui_style.colors(self.palette()))
    }

    fn palette(&self) -> Option<Palette> {
        self.theme().map(|theme| theme.palette)
    }

    fn window_list(&self, desktop: &DesktopView) -> axial_management::control::Windows {
        axial_management::control::Windows {
            view: self.viewport(desktop.viewport),
            grid: self.grid,
            windows: self
                .windows
                .iter()
                .filter_map(|w| desktop.window_summary(w.id, w.rect, w.minimized))
                .collect(),
        }
    }

    fn management_state(&self, desktop: &DesktopView) -> axial_management::State {
        axial_management::State {
            viewport: desktop.viewport,
            view: self.viewport(desktop.viewport),
            grid: self.grid,
            initial_position: self.initial_position,
            windows: self
                .windows
                .iter()
                .filter_map(|w| w.management_window(desktop))
                .collect(),
            ..Default::default()
        }
    }

    fn execute_command(
        &mut self,
        desktop: &DesktopView,
        state: &axial_management::State,
        command: &str,
        preview: Option<u64>,
    ) -> Result<(axial_management::Plan, WmResponse), String> {
        let plan = command::resolve_execution(command, state, preview)?;
        if matches!(
            plan.kind,
            PlanKind::Move(_)
                | PlanKind::Layout
                | PlanKind::Place
                | PlanKind::Window(WindowAction::Restore)
        ) && let Some(id) = plan.tiles.iter().rev().find_map(|tile| tile.id)
            && let Some(w) = self.windows.iter().find(|w| w.id.get() == id)
            && !desktop.can_focus(w.id)
        {
            return Err("input is busy on another seat".into());
        }
        let tiles = plan
            .tiles
            .iter()
            .filter_map(|tile| Some((tile.id?, tile.rect)));
        let mut out = WmResponse::default();
        self.apply(desktop, plan.kind, tiles, &mut out);
        Ok((plan, out))
    }

    fn set_viewport(&mut self, id: usize, rect: Rect) {
        let view = Viewport::new(rect, self.grid);
        self.views
            .entry(id)
            .and_modify(|v| {
                v.rect = view.rect;
                v.motion = None;
            })
            .or_insert(view);
    }

    fn zoom_viewport(&mut self, id: usize, scale: f64) {
        let view = self.views.get_mut(&id).expect("live viewport");
        view.motion = None;
        view.scale = scale;
    }

    fn remove_viewport(&mut self, id: usize) {
        self.views.remove(&id);
        self.focus.retain(|&(view, _), _| view != id);
        for window in &mut self.windows {
            window.corners.remove(&id);
        }
    }

    fn viewport(&self, id: usize) -> Rect {
        self.views[&id].rect
    }

    fn camera(&self, id: usize) -> Camera {
        self.views[&id].camera()
    }

    fn render_camera(
        &self,
        id: usize,
        now: Instant,
        observer: Camera,
        size: [u32; 2],
    ) -> (Camera, bool) {
        self.views[&id].observed_at(self.animation, now, observer, size)
    }

    fn add_seat(&mut self) {
        self.seats
            .push(Interaction::new(self.seats[0].bindings.clone()));
    }

    fn can_switch_viewport(&self, seat: usize) -> bool {
        !self.seats[seat].bindings.mod_held() && self.seats[seat].gesture.drag.is_none()
    }

    fn shaders(&self) -> &[ShaderSource] {
        &self.shaders
    }

    fn update(&mut self, desktop: &DesktopView<'_>, event: Event) -> WmResponse {
        let mut response = WmResponse::default();
        let out = &mut response;
        if self.seats[desktop.seat].gesture.drag.is_none()
            && self.seats[desktop.seat].gesture.target.is_some()
            && self.seats[desktop.seat].gesture.target != desktop.focused_window
        {
            self.finish(desktop, out);
        }
        let view = self.views[&desktop.viewport];
        match event {
            Event::WindowCreated(id) => self.windows.push(Window::new(id, view.rect)),
            Event::WindowMapped(id) => self.map_window(id, desktop, out),
            Event::WindowUnmapped(id) | Event::WindowDestroyed(id) => {
                self.remove_window(id, matches!(event, Event::WindowDestroyed(_)), desktop);
            }
            Event::FocusLost => self.focus(self.top(desktop, false), desktop, None, out),
            Event::WindowRequest(id, request) => self.request(id, request, desktop, out),
            Event::WindowActivateRequested(id) => {
                self.finish(desktop, out);
                self.show(id, desktop, out);
            }
            Event::WindowDragRequest {
                window,
                button,
                pointer,
                edges,
            } => self.start_drag(desktop, window, button, pointer, edges, out),
            Event::KeyboardKey {
                repeat,
                key,
                pressed,
                grabbed,
            } => {
                let seat = &mut self.seats[desktop.seat];
                let before = seat.bindings.mode();
                let mod_before = seat.bindings.mod_held();
                let (input, command) = seat.bindings.key(key, pressed, grabbed);
                let repeat_action = command.as_ref().and_then(Command::repeat);
                if repeat && repeat_action.is_none() {
                    return response;
                }
                out.input = if input == InputDisposition::Consume {
                    repeat_action.unwrap_or(input)
                } else {
                    input
                };
                let after = seat.bindings.mode();
                let held = seat.bindings.mod_held();
                if input == InputDisposition::EndDirections {
                    seat.key_edges.clear();
                }
                if held != mod_before {
                    seat.mod_view = held.then_some(desktop.viewport);
                    if !self
                        .seats
                        .iter()
                        .enumerate()
                        .any(|(i, s)| i != desktop.seat && s.mod_view == Some(desktop.viewport))
                    {
                        let scale = if held { self.animation.mod_zoom } else { 1. };
                        self.start_view(desktop, out).scale = scale;
                    }
                }
                // A modifier change ends the current grid gesture. Keeping a
                // resize accumulator alive while the same keys switch to pan
                // can otherwise resume it against a later focus/size.
                if self.seats[desktop.seat].gesture.drag.is_none() && before != after {
                    self.finish(desktop, out);
                }
                match command {
                    Some(Command::Custom(action)) => self.custom(action, out),
                    Some(Command::Management(mode)) => {
                        self.finish(desktop, out);
                        out.actions.push(Action::Management(mode));
                    }
                    Some(Command::Screenshot(editor)) => out.actions.push(Action::Screenshot(
                        editor.into_iter().map(Into::into).collect(),
                    )),
                    Some(Command::NextSeat) => out.actions.push(Action::NextSeat(key)),
                    Some(Command::Terminal) => {
                        out.actions.push(Action::Launch(self.terminal.clone()))
                    }
                    Some(Command::ForceClose { request_close }) => {
                        if let Some(id) = desktop.focused_window {
                            if request_close {
                                self.window_action(
                                    id,
                                    WindowAction::Close(axial_management::CloseMode::Request),
                                    desktop,
                                    out,
                                );
                            }
                            out.actions.push(Action::HoldClose(id));
                        }
                    }
                    Some(Command::ResizeFull) => {
                        if let Some(id) = desktop.focused_window
                            && let Some(rect) = desktop
                                .size_limits(id)
                                .and_then(|limits| limits.full(view.rect, self.grid))
                        {
                            self.finish(desktop, out);
                            self.apply(desktop, PlanKind::Layout, [(id.get(), rect)], out);
                        }
                    }
                    Some(Command::Window(action)) => {
                        let target = if action == WindowAction::Restore {
                            self.top(desktop, true)
                        } else {
                            desktop.focused_window
                        };
                        if let Some(id) = target {
                            self.window_action(id, action, desktop, out);
                        }
                    }
                    Some(Command::Zoom(step)) => self.zoom_by(desktop, step.into(), out),
                    Some(Command::ResetView) => {
                        self.finish(desktop, out);
                        let reset = Viewport::new(
                            Rect::new([0; 2], desktop.output_size)
                                .expect("active output has nonzero dimensions"),
                            self.grid,
                        );
                        self.start_view(desktop, out).rect = reset.rect;
                    }
                    Some(Command::Step(step, axis, direction)) => {
                        self.step(step, desktop, axis, direction, out);
                    }
                    None => {}
                }
            }
            Event::PointerMotion {
                position,
                delta,
                grabbed,
            } => {
                let gesture = &mut self.seats[desktop.seat].gesture;
                if let Some(drag) = &mut gesture.drag {
                    if !grabbed {
                        self.finish(desktop, out);
                        return response;
                    }
                    let last = std::mem::replace(&mut drag.last, position);
                    let world = [
                        (position[0] - last[0]) / view.scale,
                        (last[1] - position[1]) / view.scale,
                    ];
                    let id = gesture.target.expect("active drag has a target window");
                    if gesture.resize.is_some() {
                        self.resize_motion(desktop, id, world, out);
                    } else {
                        let movement = gesture.motion.advance(world, self.grid);
                        if movement != [0; 2] {
                            self.move_window(id, movement, out);
                        }
                    }
                    out.input = InputDisposition::Consume;
                } else if !grabbed && let Some(mode) = self.seats[desktop.seat].bindings.mode() {
                    if let Some(delta) = delta {
                        self.relative_motion(mode, desktop, delta, out);
                    }
                    out.input = InputDisposition::Consume;
                }
            }
            Event::PointerButtonPress {
                button,
                grabbed: false,
                window,
            } => {
                if let Some(action) = self.seats[desktop.seat].bindings.button(button) {
                    self.custom(action, out);
                    out.input = InputDisposition::Consume;
                } else if self.seats[desktop.seat].bindings.mode().is_some() {
                    out.input = InputDisposition::Consume;
                } else if button == LEFT
                    && let Some(id) = window
                {
                    self.activate(id, desktop, Activation::Pointer, out);
                }
            }
            Event::PointerButtonRelease { button, last } => {
                if self.seats[desktop.seat]
                    .gesture
                    .drag
                    .is_some_and(|d| d.button == button)
                {
                    self.finish(desktop, out);
                }
                if last
                    && let Some(id) = self.seats[desktop.seat].pending_reveal.take()
                    && desktop.focused_window == Some(id)
                {
                    let rect = self.window(id).rect;
                    self.reveal_window(desktop, rect, None, out);
                }
            }
            Event::PointerCancel => {
                self.seats[desktop.seat].pending_reveal = None;
                if self.seats[desktop.seat].gesture.drag.is_some() {
                    self.finish(desktop, out);
                }
            }
            Event::PointerAxis {
                vertical,
                grabbed: false,
                ..
            } if self.seats[desktop.seat].bindings.zoom() => {
                self.zoom_by(desktop, -vertical / 15., out);
                out.input = InputDisposition::Consume;
            }
            _ => {}
        }
        response
    }

    fn sync_decorations(&mut self, focused: &[(usize, WindowId)], now: Instant) {
        for window in &mut self.windows {
            for (&id, &view) in &self.views {
                let target = window.corner_target(view, self.grid, self.corner_radius);
                window.sync_corners(id, target, self.animation, now);
            }
        }
        for (key, state) in &mut self.focus {
            state.retarget(focused.contains(key), self.animation, now);
        }
        for &key in focused {
            self.focus
                .entry(key)
                .or_insert_with(|| animation::Focus::new(now));
        }
    }

    fn expire_animations(&mut self, now: Instant) -> Option<Instant> {
        self.focus
            .retain(|_, state| !state.expired(self.animation, now));
        self.closing.retain(|c| c.until > now);
        self.closing.iter().map(|c| c.until).min()
    }

    fn layout(&self, desktop: &DesktopView<'_>, now: Instant) -> Layout {
        let view = self.views[&desktop.viewport];
        let (camera, guides, motion) = view.at(self.animation, now);
        let mut next_frame = motion.is_some();
        let mut items =
            Vec::with_capacity(self.windows.len() + if guides.amount > 0. { 5 } else { 0 });
        if guides.amount > 0. && self.animation.grid_opacity > 0. {
            items.push(self.grid_guide(camera, desktop.output_size, guides));
        }
        let accent = animation::tint(self.accent().unwrap_or([0.035, 0.52, 1.]), 1.);
        let outline = |window: &Window| {
            if window.fullscreen() || window.minimized {
                return None;
            }
            let blend = self
                .focus
                .get(&(desktop.viewport, window.id))
                .map_or(animation::Blend::OFF, |s| s.at(self.animation, now));
            if self.unfocused_border.is_none() && !blend.active && blend.progress == 1. {
                return None;
            }
            Some(axial_core::Outline {
                decoration: blend.colors(self.unfocused_border.unwrap_or([0.; 4]), accent),
                shader: self.window_border,
            })
        };
        let mut closing = self.closing.iter().peekable();
        for index in 0..=self.windows.len() {
            while let Some(c) = closing.next_if(|c| c.index == index) {
                if let Some((placement, active)) =
                    c.window
                        .layout(desktop, camera, self, None, now, Some(&c.snapshot))
                {
                    items.push(LayoutItem::Snapshot(placement, c.snapshot.clone()));
                    next_frame |= active;
                }
            }
            if let Some(window) = self.windows.get(index)
                && let Some((placement, active)) =
                    window.layout(desktop, camera, self, outline(window), now, None)
            {
                items.push(LayoutItem::Window(placement));
                next_frame |= active;
            }
        }
        if guides.amount > 0. {
            let opacity = (self.animation.grid_opacity + 0.28).min(1.);
            animation::viewport_frame(
                camera.scale,
                desktop.output_size,
                axial_core::Outline {
                    decoration: guides
                        .colors([0.; 4], animation::tint(desktop.viewport_color(), opacity)),
                    shader: self.viewport_border,
                },
                &mut items,
            );
        }
        Layout {
            normal: view.normal(),
            background: self.theme().map(|theme| theme.background),
            overview: guides.amount > 0.,
            overview_border: axial_core::Outline {
                // Each peer supplies its own hue when projected.
                decoration: guides.colors([0.; 4], [0.85; 4]),
                shader: self.viewport_border,
            },
            camera: view.camera(),
            render_camera: camera,
            items,
            next_frame,
        }
    }
}
