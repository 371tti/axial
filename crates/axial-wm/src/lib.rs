mod animation;
mod api;
mod appearance;
mod bindings;
mod geometry;
mod navigation;
mod placement;

pub use api::*;

use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsString,
    time::Instant,
};

use axial_config::{
    AnimationConfig, DEFAULT_CORNER_RADIUS, DEFAULT_UNFOCUSED_BORDER_COLOR, KeyAction, Shortcuts,
};
use axial_core::{Camera, Event, InputDisposition, ShaderId, ToplevelRequest, WindowId};
use axial_management::{
    InitialPosition, Length, Palette, PlanKind, Rect, WindowAction, WindowChange,
};
use bindings::{Bindings, Command, Mode};
use geometry::{GridMotion, Resize, Viewport};
use placement::{Activation, Window};

const LEFT: u32 = 0x110;

enum ClientDrag {
    Move(GridMotion),
    Resize(Resize),
}

// Only XDG drags own a button grab. Modifier gestures can pan and resize at
// the same time, with independent sub-cell motion on each operation.
enum Gesture {
    Modifier {
        pan: GridMotion,
        resize: Option<(WindowId, Resize)>,
    },
    Client {
        window: WindowId,
        button: u32,
        last: [f64; 2],
        drag: ClientDrag,
    },
}

impl Default for Gesture {
    fn default() -> Self {
        Self::Modifier {
            pan: GridMotion::default(),
            resize: None,
        }
    }
}

impl Gesture {
    fn dragging(&self) -> bool {
        matches!(self, Self::Client { .. })
    }

    fn target(&self) -> Option<WindowId> {
        match self {
            Self::Client { window, .. } => Some(*window),
            Self::Modifier { resize, .. } => resize.as_ref().map(|(id, _)| *id),
        }
    }

    fn resizing(&self) -> Option<WindowId> {
        match self {
            Self::Client {
                window,
                drag: ClientDrag::Resize(_),
                ..
            } => Some(*window),
            Self::Modifier {
                resize: Some((id, resize)),
                ..
            } if resize.active => Some(*id),
            _ => None,
        }
    }
}

pub struct Shaders {
    pub fade: ShaderId,
    pub grid: ShaderId,
    pub window_border: ShaderId,
    pub viewport_border: ShaderId,
}

pub struct AxialWm<S> {
    pub ui_style: axial_management::UiStyle,
    shaders: Shaders,
    unfocused_border: Option<[f32; 4]>,
    corner_radius: u8,
    focus: HashMap<(usize, WindowId), animation::Focus>,
    fixed: Option<appearance::Theme>,
    relative: bool,
    theme: Option<appearance::Theme>,
    // Placement and stacking order (back to front) have one owner.
    windows: Vec<Window>,
    closing: Vec<animation::Closing<S>>,
    views: BTreeMap<usize, Viewport>,
    animation: AnimationConfig,
    seats: Vec<Interaction>,
    terminal: Vec<OsString>,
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
        if self.gesture.target() == Some(id) {
            self.gesture = Gesture::default();
        }
        if self.pending_reveal == Some(id) {
            self.pending_reveal = None;
        }
    }
}

impl<S: Clone> AxialWm<S> {
    fn zoom_by(&mut self, desktop: &impl DesktopView, steps: f64, out: &mut WmResponse) {
        if self.seats[desktop.seat()].gesture.dragging() || steps == 0. {
            return;
        }
        let current = self.views[&desktop.viewport()].scale;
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
        shaders: Shaders,
    ) -> Result<Self, String> {
        let bindings = Self::validate(shortcuts, grid, &terminal, animation)?;
        Ok(Self {
            corner_radius: DEFAULT_CORNER_RADIUS,
            unfocused_border: Some(appearance::border_color(DEFAULT_UNFOCUSED_BORDER_COLOR)),
            focus: HashMap::new(),
            ui_style: Default::default(),
            relative: false,
            fixed: None,
            theme: None,
            shaders,
            windows: Vec::new(),
            closing: Vec::new(),
            views: BTreeMap::new(),
            animation,
            seats: vec![Interaction::new(bindings)],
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
        self.corner_radius = next.corner_radius;
        self.unfocused_border = next.unfocused_border;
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

    fn custom(action: KeyAction) -> Action {
        match action {
            KeyAction::Media(key) => Action::Media(key),
            KeyAction::Launch(argv) => Action::Launch(argv.into_iter().map(Into::into).collect()),
        }
    }

    fn start_drag(
        &mut self,
        desktop: &impl DesktopView,
        id: WindowId,
        button: u32,
        pointer: [f64; 2],
        edges: Option<[i8; 2]>,
        out: &mut WmResponse,
    ) {
        if self.seats[desktop.seat()].gesture.dragging() {
            return;
        }
        let window = self.window(id);
        if window.minimized || (edges.is_some() && !window.normal()) {
            return;
        }
        self.finish(desktop, out);
        let drag = if let Some(edges) = edges {
            out.actions.push(self.window(id).configure(resizing(true)));
            ClientDrag::Resize(Resize::new(edges))
        } else {
            ClientDrag::Move(GridMotion::default())
        };
        self.seats[desktop.seat()].gesture = Gesture::Client {
            window: id,
            button,
            last: pointer,
            drag,
        };
        self.activate(id, desktop, Activation::Pointer, out);
    }

    fn finish(&mut self, desktop: &impl DesktopView, out: &mut WmResponse) {
        let gesture = std::mem::take(&mut self.seats[desktop.seat()].gesture);
        if let Some(id) = gesture.resizing()
            && !self.seats.iter().any(|s| s.gesture.resizing() == Some(id))
            && desktop.is_mapped(id)
        {
            out.actions.push(self.window(id).configure(resizing(false)));
        }
    }

    fn window_motion(
        &mut self,
        desktop: &impl DesktopView,
        id: WindowId,
        delta: [f64; 2],
        out: &mut WmResponse,
    ) {
        let index = self.window_index(id);
        let window = &mut self.windows[index];
        let (state, choose_edges) = match &mut self.seats[desktop.seat()].gesture {
            Gesture::Client {
                drag: ClientDrag::Move(motion),
                ..
            } => {
                let movement = motion.advance(delta, self.grid);
                window.translate(movement, self.animation, out);
                return;
            }
            _ if !window.normal() => return,
            Gesture::Client {
                drag: ClientDrag::Resize(state),
                ..
            } => (state, false),
            Gesture::Modifier { resize, .. } => {
                let (_, state) = resize.get_or_insert_with(|| (id, Resize::default()));
                (state, true)
            }
        };
        let next = state.motion(
            window.rect,
            delta,
            self.grid,
            desktop.size_limits(id).unwrap_or_else(|| {
                panic!("pointer resize requires desktop size limits for {id:?}")
            }),
            choose_edges,
        );
        if next != window.rect {
            window.place(next, self.animation, resizing(true), out);
        }
    }

    fn pointer_motion(
        &mut self,
        desktop: &impl DesktopView,
        position: [f64; 2],
        delta: Option<[f64; 2]>,
        grabbed: bool,
        out: &mut WmResponse,
    ) {
        let seat = &mut self.seats[desktop.seat()];
        let scale = self.views[&desktop.viewport()].scale;
        let world_delta = |[x, y]: [f64; 2]| [x / scale, -y / scale];
        match &mut seat.gesture {
            Gesture::Client { window, last, .. } => {
                if !grabbed {
                    return self.finish(desktop, out);
                }
                out.input = InputDisposition::Consume;
                let last = std::mem::replace(last, position);
                let delta = world_delta([position[0] - last[0], position[1] - last[1]]);
                let id = *window;
                self.window_motion(desktop, id, delta, out);
            }
            Gesture::Modifier { pan, .. } if !grabbed => {
                let Some(mode) = seat.bindings.mode() else {
                    return;
                };
                out.input = InputDisposition::Consume;
                let Some(delta) = delta.filter(|d| *d != [0.; 2]) else {
                    return;
                };
                let delta = world_delta(delta);
                let focused = desktop.focused_window();
                if mode != Mode::Resize {
                    let movement = pan.advance(delta, self.grid);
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
                    self.window_motion(desktop, id, delta, out);
                }
            }
            Gesture::Modifier { .. } => {}
        }
    }
}

fn resizing(active: bool) -> ConfigureRequest {
    ConfigureRequest {
        resizing: Some(active),
        ..Default::default()
    }
}

impl<S: Clone> WindowManager<S> for AxialWm<S> {
    fn global_shortcuts(
        &self,
    ) -> &[(
        axial_config::bindings::Chord,
        axial_config::bindings::GlobalShortcut,
    )] {
        &self.seats[0].bindings.map.global
    }

    fn shortcut_modifiers(&self, seat: usize) -> u8 {
        self.seats[seat].bindings.modifiers()
    }

    fn follows_appearance(&self) -> bool {
        self.relative
    }

    fn appearance_changed(&mut self, settings: axial_config::appearance::Appearance) {
        self.theme = appearance::Theme::from_settings(settings);
    }

    fn initial_size(&self, desktop: &impl DesktopView, id: WindowId) -> Option<[u32; 2]> {
        let limits = desktop.size_limits(id)?;
        Some(geometry::initial_size(
            self.viewport(desktop.viewport()),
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

    fn grid(&self) -> [u32; 2] {
        self.grid
    }
    fn placements(&self) -> impl Iterator<Item = (WindowId, Rect, bool)> {
        self.windows.iter().map(|w| (w.id, w.rect, w.minimized))
    }
    fn management_state(&self, desktop: &impl DesktopView) -> axial_management::State {
        axial_management::State {
            viewport: desktop.viewport(),
            view: self.viewport(desktop.viewport()),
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

    fn apply_plan(
        &mut self,
        desktop: &impl DesktopView,
        plan: &axial_management::Plan,
    ) -> Result<WmResponse, String> {
        let mut out = WmResponse::default();
        self.apply_placement(desktop, plan, &mut out)?;
        Ok(out)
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
        let view = self
            .views
            .get_mut(&id)
            .unwrap_or_else(|| panic!("cannot set zoom for unregistered viewport {id}"));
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
        !self.seats[seat].bindings.mod_held() && !self.seats[seat].gesture.dragging()
    }

    fn update(&mut self, desktop: &impl DesktopView<Snapshot = S>, event: Event) -> WmResponse {
        let mut response = WmResponse::default();
        let out = &mut response;
        if let Gesture::Modifier {
            resize: Some((id, _)),
            ..
        } = &self.seats[desktop.seat()].gesture
            && Some(*id) != desktop.focused_window()
        {
            self.finish(desktop, out);
        }
        let view = self.views[&desktop.viewport()];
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
                self.activate(id, desktop, Activation::Show, out);
            }
            Event::WindowDragRequest {
                window,
                button,
                pointer,
                edges,
            } => self.start_drag(desktop, window, button, pointer, edges, out),
            Event::WindowMoveTo {
                window,
                position,
                offset,
            } => {
                let grid = self.grid;
                let animation = self.animation;
                let w = self.window(window);
                if !w.minimized {
                    let top_left = [w.rect.origin()[0], w.rect.end()[1]];
                    let [x, y] = view.camera().screen_position(top_left, [0.; 2]);
                    let world = [
                        (position[0] - x) / view.scale - f64::from(offset[0]),
                        (y - position[1]) / view.scale + f64::from(offset[1]),
                    ];
                    let movement = GridMotion::default().advance(world, grid);
                    w.translate(movement, animation, out);
                }
            }
            Event::KeyboardKey {
                repeat,
                key,
                pressed,
                grabbed,
            } => {
                let seat = &mut self.seats[desktop.seat()];
                let before = seat.bindings.mode();
                let mod_before = seat.bindings.mod_held();
                let (input, command) = seat.bindings.key(key, pressed, grabbed);
                let repeat_action = command.as_ref().and_then(bindings::repeat);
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
                    seat.mod_view = held.then_some(desktop.viewport());
                    if !self
                        .seats
                        .iter()
                        .enumerate()
                        .any(|(i, s)| i != desktop.seat() && s.mod_view == Some(desktop.viewport()))
                    {
                        let scale = if held { self.animation.mod_zoom } else { 1. };
                        self.start_view(desktop, out).scale = scale;
                    }
                }
                // A modifier change ends the current grid gesture. Keeping a
                // resize accumulator alive while the same keys switch to pan
                // can otherwise resume it against a later focus/size.
                if !self.seats[desktop.seat()].gesture.dragging() && before != after {
                    self.finish(desktop, out);
                }
                match command {
                    Some(Command::Custom(action)) => out.actions.push(Self::custom(action)),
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
                        if let Some(id) = desktop.focused_window() {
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
                        if let Some(id) = desktop.focused_window()
                            && let Some(rect) = desktop
                                .size_limits(id)
                                .and_then(|limits| limits.full(view.rect, self.grid))
                        {
                            self.finish(desktop, out);
                            self.apply_layout(PlanKind::Layout, std::iter::once((id, rect)), out);
                        }
                    }
                    Some(Command::Window(action)) => {
                        let target = if action == WindowAction::Restore {
                            self.top(desktop, true)
                        } else {
                            desktop.focused_window()
                        };
                        if let Some(id) = target {
                            self.window_action(id, action, desktop, out);
                        }
                    }
                    Some(Command::Zoom(step)) => self.zoom_by(desktop, step.into(), out),
                    Some(Command::ResetView) => {
                        self.finish(desktop, out);
                        let reset = Viewport::new(
                            Rect::new([0; 2], desktop.output_size()).expect(
                                "resetting the viewport requires a nonzero active output size",
                            ),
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
                self.pointer_motion(desktop, position, delta, grabbed, out);
            }
            Event::PointerButtonPress {
                button,
                grabbed: false,
                window,
            } => {
                if let Some(action) = self.seats[desktop.seat()].bindings.button(button) {
                    out.actions.push(Self::custom(action));
                    out.input = InputDisposition::Consume;
                } else if self.seats[desktop.seat()].bindings.mode().is_some() {
                    out.input = InputDisposition::Consume;
                } else if button == LEFT
                    && let Some(id) = window
                {
                    self.activate(id, desktop, Activation::Pointer, out);
                }
            }
            Event::PointerButtonRelease { button, last } => {
                if matches!(self.seats[desktop.seat()].gesture,
                    Gesture::Client { button: held, .. } if held == button)
                {
                    self.finish(desktop, out);
                }
                if last
                    && let Some(id) = self.seats[desktop.seat()].pending_reveal.take()
                    && desktop.focused_window() == Some(id)
                {
                    let rect = self.window(id).rect;
                    self.reveal_window(desktop, rect, None, out);
                }
            }
            Event::PointerCancel => {
                self.seats[desktop.seat()].pending_reveal = None;
                if self.seats[desktop.seat()].gesture.dragging() {
                    self.finish(desktop, out);
                }
            }
            Event::PointerAxis {
                vertical,
                grabbed: false,
                ..
            } if self.seats[desktop.seat()].bindings.zoom() => {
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

    fn layout(&self, desktop: &impl DesktopView<Snapshot = S>, now: Instant) -> Layout<S> {
        let view = self.views[&desktop.viewport()];
        let (camera, guides, motion) = view.at(self.animation, now);
        let mut next_frame = motion.is_some();
        let mut items =
            Vec::with_capacity(self.windows.len() + if guides.amount > 0. { 5 } else { 0 });
        if guides.amount > 0. && self.animation.grid_opacity > 0. {
            items.push(self.grid_guide(camera, desktop.output_size(), guides));
        }
        let accent = animation::tint(self.accent().unwrap_or([0.035, 0.52, 1.]), 1.);
        let outline = |window: &Window| {
            if window.fullscreen() || window.minimized {
                return None;
            }
            let blend = self
                .focus
                .get(&(desktop.viewport(), window.id))
                .map_or(animation::Blend::OFF, |s| s.at(self.animation, now));
            if self.unfocused_border.is_none() && !blend.active && blend.progress == 1. {
                return None;
            }
            Some(axial_core::Outline {
                decoration: blend.colors(self.unfocused_border.unwrap_or([0.; 4]), accent),
                shader: self.shaders.window_border,
            })
        };
        let mut append = |window: &Window, snapshot: Option<&WindowSnapshot<S>>| {
            if let Some((placement, active)) =
                window.layout(desktop, camera, self, outline(window), now, snapshot)
            {
                next_frame |= active;
                items.push(match snapshot {
                    Some(snapshot) => LayoutItem::Snapshot(placement, snapshot.clone()),
                    None => LayoutItem::Window(placement),
                });
            }
        };
        let mut closing = self.closing.iter().peekable();
        for index in 0..=self.windows.len() {
            while let Some(c) = closing.next_if(|c| c.index == index) {
                append(&c.window, Some(&c.snapshot));
            }
            if let Some(window) = self.windows.get(index) {
                append(window, None);
            }
        }
        if guides.amount > 0. {
            let opacity = (self.animation.grid_opacity + 0.28).min(1.);
            animation::viewport_frame(
                camera.scale,
                desktop.output_size(),
                axial_core::Outline {
                    decoration: guides
                        .colors([0.; 4], animation::tint(desktop.viewport_color(), opacity)),
                    shader: self.shaders.viewport_border,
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
                shader: self.shaders.viewport_border,
            },
            camera: view.camera(),
            render_camera: camera,
            items,
            next_frame,
        }
    }
}
