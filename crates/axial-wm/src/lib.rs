mod animation;
mod appearance;
mod bindings;
mod geometry;
mod keys;
mod management;
mod media;
mod navigation;

use axial_management::Rect;
use bindings::{Bindings, Command, KeyAction, Mode};
use geometry::{GridMotion, Resize, Viewport};
use std::collections::BTreeMap;
use std::{ffi::OsString, time::Instant};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Event, FADE_SHADER, GRID_SHADER,
    InputDisposition, Layout, LayoutItem, ShaderId, ShaderSource, ToplevelRequest, WindowId,
    WindowManager, WmResponse,
};

pub const DEFAULT_GRID: [u32; 2] = [120, 135];
const LEFT: u32 = 0x110;

pub use animation::AnimationConfig;
use axial_management::Palette;
pub use bindings::Shortcuts;

struct Window {
    id: WindowId,
    rect: Rect,
    minimized: bool,
    fill: Option<Fill>,
    motion: Option<animation::WindowMotion>,
}

/// Maximize and fullscreen share one restore rectangle until both are cleared.
#[derive(Clone, Copy)]
struct Fill {
    restore: Rect,
    maximized: bool,
    fullscreen: bool,
}

impl Fill {
    /// Resolve the entire transition before changing the window. A repeated
    /// request keeps its World position even when another seat moved the view.
    fn resolve(
        current: Option<Self>,
        rect: Rect,
        change: &ConfigureRequest,
        full: impl FnOnce() -> Option<Rect>,
    ) -> Option<(Rect, Option<Self>)> {
        let maximized = change
            .maximized
            .unwrap_or_else(|| current.is_some_and(|f| f.maximized));
        let fullscreen = change
            .fullscreen
            .unwrap_or_else(|| current.is_some_and(|f| f.fullscreen));
        let restore = current.map_or(rect, |f| f.restore);
        if !maximized && !fullscreen {
            return Some((restore, None));
        }
        let target = if current.is_some_and(|f| f.fullscreen == fullscreen) {
            rect
        } else {
            full()?
        };
        Some((
            target,
            Some(Self {
                restore,
                maximized,
                fullscreen,
            }),
        ))
    }
}

impl Window {
    fn new(id: WindowId, rect: Rect) -> Self {
        Self {
            id,
            rect,
            // The first map and restoring from minimize share the same transition.
            minimized: true,
            fill: None,
            motion: None,
        }
    }

    fn place(
        &mut self,
        rect: Rect,
        request: ConfigureRequest,
        animation: AnimationConfig,
        now: Instant,
    ) -> Action {
        self.retarget(animation, now);
        self.rect = rect;
        self.configure(request)
    }

    fn configure(&self, mut request: ConfigureRequest) -> Action {
        request.size = Some(self.rect.size());
        Action::Configure(self.id, request)
    }

    fn movable(&self) -> bool {
        !self.minimized && self.fill.is_none()
    }

    fn set_minimized(&mut self, minimized: bool, actions: &mut Vec<Action>) {
        self.minimized = minimized;
        actions.push(Action::Minimized(self.id, minimized));
    }
}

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

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShaderConfig {
    pub focus_border: Option<std::path::PathBuf>,
    pub viewport_border: Option<std::path::PathBuf>,
    pub grid: Option<std::path::PathBuf>,
}

pub struct AxialWm {
    shaders: Vec<ShaderSource>,
    focus_border: ShaderId,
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
}

struct Interaction {
    bindings: Bindings,
    mod_view: Option<usize>,
    gesture: Gesture,
    key_edges: std::collections::HashMap<WindowId, [i8; 2]>,
}

impl Interaction {
    fn new(bindings: Bindings) -> Self {
        Self {
            bindings,
            mod_view: None,
            gesture: Gesture::default(),
            key_edges: Default::default(),
        }
    }
    fn forget_window(&mut self, id: WindowId) {
        self.key_edges.remove(&id);
        if self.gesture.target == Some(id) {
            self.gesture = Gesture::default();
        }
    }
}

impl AxialWm {
    pub fn new(
        shortcuts: Shortcuts,
        grid: [u32; 2],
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
            focus_border: border(config.focus_border)?,
            relative: false,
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
        })
    }

    pub fn follow_appearance(&mut self, relative: bool) {
        self.relative = relative;
    }

    fn theme(&self) -> Option<&appearance::Theme> {
        self.theme.as_ref().filter(|_| self.relative)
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
    pub fn reconfigure(
        &mut self,
        shortcuts: Shortcuts,
        terminal: Vec<String>,
        animation: AnimationConfig,
    ) -> Result<(), String> {
        let bindings = Self::validate(shortcuts, self.grid, &terminal, animation)?;
        for seat in &mut self.seats {
            seat.bindings = bindings.clone();
        }
        self.terminal = terminal.into_iter().map(Into::into).collect();
        if self.animation != animation {
            // Never reinterpret old transitions with a new duration or curve.
            self.closing.clear();
            for window in &mut self.windows {
                window.motion = None;
            }
            for view in self.views.values_mut() {
                view.motion = None;
            }
            self.animation = animation;
        }
        Ok(())
    }

    fn custom(&mut self, action: KeyAction, actions: &mut Vec<Action>) {
        match action {
            KeyAction::Media(key) => self.media.send(key),
            KeyAction::Launch(argv) => {
                actions.push(Action::Launch(argv.into_iter().map(Into::into).collect()))
            }
        }
    }

    fn window(&mut self, id: WindowId) -> &mut Window {
        self.windows
            .iter_mut()
            .find(|w| w.id == id)
            .expect("live WM window")
    }

    fn start_window(&mut self, id: WindowId, actions: &mut Vec<Action>) -> &mut Window {
        let config = self.animation;
        let window = self.window(id);
        window.retarget(config, Instant::now());
        actions.push(Action::Redraw);
        window
    }

    fn raise(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        // Keep transient children above their parent, including cross-client dialogs.
        let mut children = std::collections::HashMap::<_, Vec<_>>::new();
        for w in &self.windows {
            if !w.minimized
                && let Some((parent, modal)) = desktop.parent(w.id)
                && desktop.window(w.id).is_some_and(|v| v.mapped)
            {
                children.entry(parent).or_default().push((w.id, modal));
            }
        }
        if !children.contains_key(&id) {
            let index = self.windows.iter().position(|w| w.id == id).unwrap();
            if index + 1 != self.windows.len() {
                self.windows[index..].rotate_left(1);
                actions.push(Action::Redraw);
            }
            actions.push(Action::Focus(Some(id)));
            return;
        }
        let mut focus = id;
        let mut group = vec![id];
        let mut i = 0;
        while i < group.len() {
            let parent = group[i];
            if let Some(kids) = children.remove(&parent) {
                if focus == parent
                    && let Some(&(modal, _)) = kids.iter().rev().find(|(_, modal)| *modal)
                {
                    focus = modal;
                }
                group.extend(kids.into_iter().map(|(child, _)| child));
            }
            i += 1;
        }
        self.raise_group(group, focus, actions);
    }

    fn raise_group(&mut self, group: Vec<WindowId>, focus: WindowId, actions: &mut Vec<Action>) {
        let rank: std::collections::HashMap<_, _> = group
            .into_iter()
            .enumerate()
            .map(|(index, id)| (id, index))
            .collect();
        self.windows.sort_by_key(|w| rank.get(&w.id).copied());
        actions.push(Action::Redraw);
        actions.push(Action::Focus(Some(focus)));
    }

    fn top(&self, desktop: &DesktopView<'_>, minimized: bool) -> Option<WindowId> {
        self.windows
            .iter()
            .rev()
            .find(|w| w.minimized == minimized && desktop.window(w.id).is_some_and(|v| v.mapped))
            .map(|w| w.id)
    }

    fn hide(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        let mut was_resizing = false;
        for seat in &mut self.seats {
            if seat.gesture.target == Some(id) {
                was_resizing |= seat.gesture.resize.is_some();
                seat.forget_window(id);
            }
        }
        if was_resizing {
            actions.push(self.window(id).configure(resizing(false)));
        }
        self.start_window(id, actions).set_minimized(true, actions);
        if desktop.focused_window == Some(id) {
            actions.push(Action::Focus(self.top(desktop, false)));
        }
    }

    fn show(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        self.start_window(id, actions).set_minimized(false, actions);
        self.raise(id, desktop, actions);
    }

    fn focus_at(
        &mut self,
        id: WindowId,
        target: Rect,
        desktop: &DesktopView<'_>,
        actions: &mut Vec<Action>,
    ) {
        self.start_view(desktop).rect = target;
        self.show(id, desktop, actions);
    }

    fn focused_index(&self, desktop: &DesktopView<'_>) -> Option<usize> {
        let id = desktop.focused_window?;
        self.windows.iter().position(|w| w.id == id && w.movable())
    }

    fn start_drag(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        button: u32,
        pointer: [f64; 2],
        edges: Option<[i8; 2]>,
        actions: &mut Vec<Action>,
    ) {
        if self.seats[desktop.seat].gesture.drag.is_some() {
            return;
        }
        let window = self.window(id);
        if !window.movable() {
            return;
        }
        self.finish(desktop, actions);
        let gesture = &mut self.seats[desktop.seat].gesture;
        gesture.target = Some(id);
        gesture.drag = Some(ClientDrag {
            button,
            last: pointer,
        });
        gesture.resize = edges.map(Resize::new);
        if edges.is_some() {
            actions.push(self.window(id).configure(resizing(true)));
        }
        self.raise(id, desktop, actions);
    }

    fn finish(&mut self, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        let gesture = std::mem::take(&mut self.seats[desktop.seat].gesture);
        if let Some(id) = gesture.resizing()
            && !self.seats.iter().any(|s| s.gesture.resizing() == Some(id))
            && desktop.window(id).is_some_and(|w| w.mapped)
        {
            actions.push(self.window(id).configure(resizing(false)));
        }
    }

    fn request(
        &mut self,
        id: WindowId,
        request: ToplevelRequest,
        desktop: &DesktopView,
        actions: &mut Vec<Action>,
    ) {
        let mut change = ConfigureRequest::default();
        match request {
            ToplevelRequest::Close => return actions.push(Action::Close(id)),
            ToplevelRequest::Minimized(value) if self.window(id).minimized == value => return,
            ToplevelRequest::Minimized(true) => return self.hide(id, desktop, actions),
            ToplevelRequest::Minimized(false) => {
                return self.start_window(id, actions).set_minimized(false, actions);
            }
            ToplevelRequest::Maximized(value) => change.maximized = Some(value),
            ToplevelRequest::Fullscreen(value) => change.fullscreen = Some(value),
        }
        if self.seats[desktop.seat].gesture.target == Some(id) {
            self.finish(desktop, actions);
        }
        let view = self.viewport(desktop.viewport);
        let grid = self.grid;
        let window = self.window(id);
        let Some((target, fill)) = Fill::resolve(window.fill, window.rect, &change, || {
            desktop.size_limits(id).unwrap().full(view, grid)
        }) else {
            return actions.push(window.configure(ConfigureRequest::default()));
        };
        window.fill = fill;
        self.place(id, target, change, actions);
    }

    fn place(
        &mut self,
        id: WindowId,
        rect: Rect,
        request: ConfigureRequest,
        actions: &mut Vec<Action>,
    ) {
        let animation = self.animation;
        actions.push(
            self.window(id)
                .place(rect, request, animation, Instant::now()),
        );
        actions.push(Action::Redraw);
    }

    fn move_window(&mut self, id: WindowId, delta: [i64; 2], actions: &mut Vec<Action>) -> bool {
        if let Some(rect) = self.window(id).rect.translated(delta) {
            self.start_window(id, actions).rect = rect;
            return true;
        }
        false
    }

    fn move_view(
        &mut self,
        desktop: &DesktopView<'_>,
        delta: [i64; 2],
        carry: Option<WindowId>,
        actions: &mut Vec<Action>,
    ) {
        if delta == [0; 2] {
            return;
        }
        let Some(rect) = self.viewport(desktop.viewport).translated(delta) else {
            return;
        };
        if let Some(id) = carry
            && !self.move_window(id, delta, actions)
        {
            return;
        }
        self.start_view(desktop).rect = rect;
        actions.push(Action::Redraw);
    }

    fn resize_motion(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        delta: [f64; 2],
        actions: &mut Vec<Action>,
    ) {
        let rect = self.window(id).rect;
        let gesture = &mut self.seats[desktop.seat].gesture;
        gesture.target = Some(id);
        let state = gesture.resize.get_or_insert_default();
        let next = state.motion(
            rect,
            delta,
            self.grid,
            desktop.size_limits(id).unwrap(),
            gesture.drag.is_none(),
        );
        if next != rect {
            self.place(id, next, resizing(true), actions);
        }
    }

    fn relative_motion(
        &mut self,
        mode: Mode,
        desktop: &DesktopView<'_>,
        delta: [f64; 2],
        actions: &mut Vec<Action>,
    ) {
        if delta == [0.; 2] {
            return;
        }
        let delta = [delta[0], -delta[1]].map(|d| d / self.views[&desktop.viewport].scale);
        let focused = self.focused_index(desktop).map(|i| self.windows[i].id);
        if mode != Mode::Resize {
            let movement = self.seats[desktop.seat]
                .gesture
                .motion
                .advance(delta, self.grid);
            self.move_view(
                desktop,
                movement,
                focused.filter(|_| matches!(mode, Mode::Carry | Mode::CarryResize)),
                actions,
            );
        }
        if matches!(mode, Mode::Resize | Mode::CarryResize)
            && let Some(id) = focused
        {
            self.resize_motion(desktop, id, delta, actions);
        }
    }
}

fn normal_state() -> ConfigureRequest {
    ConfigureRequest {
        maximized: Some(false),
        fullscreen: Some(false),
        ..resizing(false)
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

    fn palette(&self) -> Option<Palette> {
        self.theme().map(|theme| theme.palette)
    }

    fn management_state(&self, desktop: &DesktopView) -> axial_management::State {
        self.snapshot(desktop)
    }

    fn apply_plan(&mut self, desktop: &DesktopView, plan: &axial_management::Plan) -> Vec<Action> {
        self.apply(desktop, plan)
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

    fn remove_viewport(&mut self, id: usize) {
        self.views.remove(&id);
    }

    fn viewport(&self, id: usize) -> Rect {
        self.views[&id].rect
    }

    fn camera(&self, id: usize) -> Camera {
        self.views[&id].camera()
    }

    fn add_seat(&mut self) {
        self.seats
            .push(Interaction::new(self.seats[0].bindings.clone()));
    }

    fn can_switch_viewport(&self) -> bool {
        !self.seats[0].bindings.mod_held() && self.seats[0].gesture.drag.is_none()
    }

    fn shaders(&self) -> &[ShaderSource] {
        &self.shaders
    }

    fn update(&mut self, desktop: &DesktopView<'_>, event: Event) -> WmResponse {
        let mut response = WmResponse::default();
        let actions = &mut response.actions;
        if self.seats[desktop.seat].gesture.drag.is_none()
            && self.seats[desktop.seat].gesture.target.is_some()
            && self.seats[desktop.seat].gesture.target != desktop.focused_window
        {
            self.finish(desktop, actions);
        }
        let view = self.views[&desktop.viewport];
        match event {
            Event::WindowCreated(id) => self.windows.push(Window::new(id, view.rect)),
            Event::WindowMapped(id) => {
                self.closing.retain(|c| c.window.id != id);
                let size = desktop.window(id).unwrap().size.unwrap();
                let cascade = if desktop.parent(id).is_some() {
                    0
                } else {
                    (self.windows.len() - 1) % 6
                };
                let area =
                    geometry::usable(view.rect, desktop.work_area, self.grid).unwrap_or(view.rect);
                let grid = self.grid;
                let limits = desktop.size_limits(id).unwrap();
                let normal = geometry::initial_rect(area, size, limits, grid, cascade);
                let window = self.window(id);
                // The launch token and final size limits can arrive after
                // an initial maximize request but before the first buffer.
                let target = if let Some(fill) = &mut window.fill {
                    fill.restore = normal;
                    limits.full(view.rect, grid)
                } else {
                    Some(normal)
                };
                window.rect = target.unwrap_or(normal);
                if target.is_none() {
                    window.fill = None;
                    actions.push(window.configure(normal_state()));
                } else if size != window.rect.size() {
                    actions.push(window.configure(ConfigureRequest::default()));
                }
                self.show(id, desktop, actions);
            }
            Event::WindowUnmapped(id) | Event::WindowDestroyed(id) => {
                for seat in &mut self.seats {
                    seat.forget_window(id);
                }
                if let Some(index) = self.windows.iter().position(|w| w.id == id) {
                    let destroyed = matches!(event, Event::WindowDestroyed(_));
                    let window = if destroyed {
                        self.windows.remove(index)
                    } else {
                        std::mem::replace(&mut self.windows[index], Window::new(id, view.rect))
                    };
                    self.animate_close(window, index, desktop);
                    // Each exit is drawn after this many live stacking entries.
                    if destroyed {
                        for c in &mut self.closing {
                            if c.index > index {
                                c.index -= 1;
                            }
                        }
                    }
                }
                if desktop.focused_window == Some(id) {
                    actions.push(Action::Focus(self.top(desktop, false)));
                }
            }
            Event::WindowRequest(id, request) => self.request(id, request, desktop, actions),
            Event::WindowActivateRequested(id) => {
                self.finish(desktop, actions);
                let target = view.rect.centered_on(self.window(id).rect, self.grid);
                self.focus_at(id, target, desktop, actions);
            }
            Event::WindowDragRequest {
                window,
                button,
                pointer,
                edges,
            } => self.start_drag(desktop, window, button, pointer, edges, actions),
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
                response.input = if input == InputDisposition::Consume {
                    repeat_action.unwrap_or(input)
                } else {
                    input
                };
                let after = seat.bindings.mode();
                let held = seat.bindings.mod_held();
                if mod_before && !held {
                    response.input = InputDisposition::EndDirections;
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
                        self.start_view(desktop).mod_zoom(scale);
                        actions.push(Action::Redraw);
                    }
                }
                // A modifier change ends the current grid gesture. Keeping a
                // resize accumulator alive while the same keys switch to pan
                // can otherwise resume it against a later focus/size.
                if self.seats[desktop.seat].gesture.drag.is_none() && before != after {
                    self.finish(desktop, actions);
                }
                match command {
                    Some(Command::Custom(action)) => self.custom(action, actions),
                    Some(Command::Management(mode)) => {
                        self.finish(desktop, actions);
                        actions.push(Action::Management(mode));
                    }
                    Some(Command::Screenshot) => actions.push(Action::Screenshot),
                    Some(Command::Terminal) => actions.push(Action::Launch(self.terminal.clone())),
                    Some(Command::Close) => {
                        if let Some(id) = desktop.focused_window {
                            actions.push(Action::Close(id));
                        }
                    }
                    Some(Command::Minimize) => {
                        if let Some(id) = desktop.focused_window {
                            self.hide(id, desktop, actions);
                        }
                    }
                    Some(Command::Restore) => {
                        if let Some(id) = self.top(desktop, true) {
                            self.show(id, desktop, actions);
                        }
                    }
                    Some(Command::ResetView) => {
                        self.finish(desktop, actions);
                        let reset = Viewport::new(
                            Rect::new([0; 2], desktop.output_size).unwrap(),
                            self.grid,
                        );
                        self.start_view(desktop).rect = reset.rect;
                        actions.push(Action::Redraw);
                    }
                    Some(Command::Step(step, axis, direction)) => {
                        self.step(step, desktop, axis, direction, actions);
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
                        self.finish(desktop, actions);
                        return response;
                    }
                    let last = std::mem::replace(&mut drag.last, position);
                    let world = [
                        (position[0] - last[0]) / view.scale,
                        (last[1] - position[1]) / view.scale,
                    ];
                    let id = gesture.target.unwrap();
                    if gesture.resize.is_some() {
                        self.resize_motion(desktop, id, world, actions);
                    } else {
                        let movement = gesture.motion.advance(world, self.grid);
                        if movement != [0; 2] {
                            self.move_window(id, movement, actions);
                        }
                    }
                    response.input = InputDisposition::Consume;
                } else if !grabbed && let Some(mode) = self.seats[desktop.seat].bindings.mode() {
                    if let Some(delta) = delta {
                        self.relative_motion(mode, desktop, delta, actions);
                    }
                    response.input = InputDisposition::Consume;
                }
            }
            Event::PointerButton {
                button,
                pressed,
                grabbed,
                window,
            } => {
                if !pressed
                    && self.seats[desktop.seat]
                        .gesture
                        .drag
                        .is_some_and(|d| d.button == button)
                {
                    self.finish(desktop, actions);
                    response.input = InputDisposition::Consume;
                } else if !grabbed
                    && pressed
                    && let Some(action) = self.seats[desktop.seat].bindings.button(button)
                {
                    self.custom(action, actions);
                    response.input = InputDisposition::Consume;
                } else if !grabbed && self.seats[desktop.seat].bindings.mode().is_some() {
                    response.input = InputDisposition::Consume;
                } else if !grabbed
                    && pressed
                    && button == LEFT
                    && let Some(id) = window
                {
                    self.raise(id, desktop, actions);
                }
            }
            Event::PointerAxis {
                vertical,
                grabbed: false,
                ..
            } if self.seats[desktop.seat].bindings.zoom() => {
                if self.seats[desktop.seat].gesture.drag.is_none() && vertical != 0. {
                    let scale = (view.scale * (-vertical * 0.01).exp()).clamp(0.05, 20.);
                    if scale != view.scale {
                        self.start_view(desktop)
                            .zoom_at(desktop.pointer_position, scale);
                        actions.push(Action::Redraw);
                    }
                }
                response.input = InputDisposition::Consume;
            }
            _ => {}
        }
        response
    }

    fn expire_animations(&mut self, now: Instant) -> Option<Instant> {
        self.closing.retain(|c| c.until > now);
        self.closing.iter().map(|c| c.until).min()
    }

    fn layout(&self, desktop: &DesktopView<'_>, now: Instant) -> Layout {
        let view = self.views[&desktop.viewport];
        let (camera, guides, mut next_frame) = view.at(self.animation, now);
        let mut items = Vec::with_capacity(self.windows.len() + if guides > 0. { 5 } else { 0 });
        if guides > 0. && self.animation.grid_opacity > 0. {
            items.push(self.grid_guide(camera, desktop.output_size, guides));
        }
        let focus = axial_core::Outline {
            color: animation::tint(self.accent().unwrap_or([0.035, 0.52, 1.]), 1.),
            shader: self.focus_border,
        };
        let mut closing = self.closing.iter().peekable();
        for index in 0..=self.windows.len() {
            while let Some(c) = closing.next_if(|c| c.index == index) {
                if let Some((placement, active)) = c.window.layout(
                    desktop,
                    camera,
                    self.animation,
                    focus,
                    now,
                    Some(&c.snapshot),
                ) {
                    items.push(LayoutItem::Snapshot(placement, c.snapshot.clone()));
                    next_frame |= active;
                }
            }
            if let Some(window) = self.windows.get(index)
                && let Some((placement, active)) =
                    window.layout(desktop, camera, self.animation, focus, now, None)
            {
                items.push(LayoutItem::Window(placement));
                next_frame |= active;
            }
        }
        if guides > 0. {
            let opacity = (self.animation.grid_opacity + 0.28).min(1.) * guides;
            animation::viewport_frame(
                view.normal(),
                camera,
                desktop.output_size,
                axial_core::Outline {
                    color: animation::tint(self.accent().unwrap_or([0.35, 0.68, 1.]), opacity),
                    shader: self.viewport_border,
                },
                &mut items,
            );
        }
        Layout {
            normal: view.normal(),
            background: self.theme().map(|theme| theme.background),
            overview: (guides > 0.).then_some(camera),
            overview_border: self
                .accent()
                .map_or([0.8, 0.55, 0.18, 0.85], |rgb| animation::tint(rgb, 0.85)),
            camera: view.camera(),
            render_camera: camera,
            items,
            next_frame,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::pan;

    #[test]
    fn fullscreen_preserves_maximize_and_restores_the_first_rect() {
        let original = Rect::new([-120, 135], [360, 270]).unwrap();
        let view = Rect::new([0; 2], [1920, 1080]).unwrap();
        let max = |v| ConfigureRequest {
            maximized: Some(v),
            ..Default::default()
        };
        let full = |v| ConfigureRequest {
            fullscreen: Some(v),
            ..Default::default()
        };
        let (r, state) = Fill::resolve(None, original, &max(true), || Some(view)).unwrap();
        assert_eq!(r, view);
        assert!(Fill::resolve(state, r, &full(true), || None).is_none());
        let (r, state) = Fill::resolve(state, r, &full(true), || Some(view)).unwrap();
        let (r, state) =
            Fill::resolve(state, r, &full(true), || panic!("already fullscreen")).unwrap();
        let (r, state) = Fill::resolve(state, r, &full(false), || Some(view)).unwrap();
        assert_eq!(r, view);
        let (r, state) = Fill::resolve(state, r, &max(false), || None).unwrap();
        assert_eq!(r, original);
        assert!(state.is_none());
    }

    #[test]
    fn panning_keeps_subpixel_motion_even_far_from_zero() {
        let mut camera = Camera {
            origin: [1 << 60, -(1 << 60)],
            fractional_offset: [0.25, 0.75],
            scale: 1.,
        };
        for _ in 0..10_000 {
            pan(&mut camera, [0.0001, -0.0001]);
        }
        assert_eq!(camera.origin, [(1 << 60) + 1, -(1 << 60) - 1]);
        let point = [(1 << 60) + 400, -(1 << 60) + 200];
        let cursor = camera.screen_position(point, [0.; 2]);
        assert!((cursor[0] - 398.75).abs() < 1e-8);
        assert!((cursor[1] + 200.25).abs() < 1e-8);
    }

    #[test]
    fn panning_clamps_only_at_world_limits() {
        let mut camera = Camera {
            origin: [1, -1],
            ..Camera::default()
        };
        pan(&mut camera, [i64::MAX as f64, i64::MIN as f64]);
        assert_eq!(camera.origin, [i64::MAX, i64::MIN]);
    }
}
