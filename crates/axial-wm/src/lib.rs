mod animation;
mod bindings;
mod geometry;
mod keys;
mod management;
mod media;

use bindings::{Bindings, Command, KeyAction, Mode};
use geometry::{GridMotion, Placement, Resize, Viewport, snap};
use std::{ffi::OsString, time::Instant};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Event, FADE_SHADER, GRID_SHADER,
    InputDisposition, Layout, LayoutItem, ShaderSource, WindowId, WindowManager, WmResponse,
};

pub const DEFAULT_GRID: [u32; 2] = [120, 135];
const LEFT: u32 = 0x110;

pub use animation::AnimationConfig;
pub use bindings::Shortcuts;

struct Window {
    id: WindowId,
    placement: Placement,
    minimized: bool,
    maximized: bool,
    fullscreen: bool,
    restore_size: Option<[u32; 2]>,
    motion: Option<animation::WindowMotion>,
}

impl Window {
    fn new(id: WindowId) -> Self {
        Self {
            id,
            placement: Placement {
                anchor: [0; 2],
                fraction: [0.; 2],
                far_edge: [false; 2],
                scale: 1.,
            },
            // The first map and restoring from minimize share the same transition.
            minimized: true,
            maximized: false,
            fullscreen: false,
            restore_size: None,
            motion: None,
        }
    }

    fn fills(&self) -> bool {
        self.maximized || self.fullscreen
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
    motion: GridMotion,
    target: Option<WindowId>,
    resize: Option<Resize>,
}

pub struct AxialWm {
    // Placement and stacking order (back to front) have one owner.
    windows: Vec<Window>,
    view: Viewport,
    animation: AnimationConfig,
    view_motion: Option<animation::ViewMotion>,
    bindings: Bindings,
    terminal: Vec<OsString>,
    media: media::MediaControls,
    grid: [u32; 2],
    gesture: Gesture,
    drag: Option<ClientDrag>,
}

impl AxialWm {
    pub fn new(
        shortcuts: Shortcuts,
        grid: [u32; 2],
        terminal: Vec<String>,
        animation: AnimationConfig,
    ) -> Result<Self, String> {
        animation.validate()?;
        if !grid.iter().all(|&n| n > 0 && n <= i32::MAX as u32) {
            return Err("grid needs two positive dimensions no greater than 2147483647".into());
        }
        if terminal.first().is_none_or(|arg| arg.trim().is_empty())
            || terminal.iter().any(|arg| arg.contains('\0'))
        {
            return Err("terminal needs an executable followed by optional arguments".into());
        }
        Ok(Self {
            windows: Vec::new(),
            view: Viewport::default(),
            animation,
            view_motion: None,
            bindings: Bindings::new(shortcuts)?,
            media: Default::default(),
            terminal: terminal.into_iter().map(Into::into).collect(),
            grid,
            gesture: Gesture::default(),
            drag: None,
        })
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

    fn start_window(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        let (view, config) = (self.view, self.animation);
        self.window(id)
            .retarget(desktop, view, config, Instant::now());
        actions.push(Action::Redraw);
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
        if self.gesture.target == Some(id) {
            self.finish(desktop, actions);
        }
        self.start_window(id, desktop, actions);
        self.window(id).minimized = true;
        actions.push(Action::Minimized(id, true));
        if desktop.focused_window.is_none_or(|focused| focused == id) {
            actions.push(Action::Focus(self.top(desktop, false)));
        }
    }

    fn show(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        self.start_window(id, desktop, actions);
        self.window(id).minimized = false;
        actions.push(Action::Minimized(id, false));
        self.raise(id, desktop, actions);
    }

    fn focused(&self, desktop: &DesktopView<'_>) -> Option<WindowId> {
        let id = desktop.focused_window?;
        self.windows
            .iter()
            .find(|w| w.id == id && !w.minimized && !w.fills())
            .map(|w| w.id)
    }

    fn start_drag(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        drag: ClientDrag,
        edges: Option<[i8; 2]>,
        actions: &mut Vec<Action>,
    ) {
        if self.drag.is_some() {
            return;
        }
        let window = self.window(id);
        if window.minimized || window.fills() {
            return;
        }
        self.finish(desktop, actions);
        let Some(size) = requested_size(desktop, id) else {
            return;
        };
        if let Some(edges) = edges {
            self.window(id).placement.anchor_resize(size, edges);
            self.gesture.resize = Some(resize_state(desktop, id, size, edges));
            actions.push(resize(id, size, true));
        }
        self.gesture.target = Some(id);
        self.drag = Some(drag);
        self.raise(id, desktop, actions);
    }

    fn finish(&mut self, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        let gesture = std::mem::take(&mut self.gesture);
        let dragging = self.drag.take().is_some();
        if let (Some(id), Some(r)) = (gesture.target, gesture.resize)
            && (dragging || r.active)
            && desktop.window(id).is_some_and(|w| w.mapped)
        {
            actions.push(resize(id, r.size, false));
        }
    }

    fn move_window(&mut self, id: WindowId, delta: [i64; 2]) {
        let w = self.window(id);
        for (anchor, d) in w.placement.anchor.iter_mut().zip(delta) {
            *anchor = anchor.saturating_add(d);
        }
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
        self.start_view(desktop);
        for (origin, d) in self.view.normal.origin.iter_mut().zip(delta) {
            *origin = origin.saturating_add(d);
        }
        if let Some(id) = carry {
            self.move_window(id, delta);
        }
        actions.push(Action::Redraw);
    }

    fn resize_motion(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        delta: [f64; 2],
        actions: &mut Vec<Action>,
    ) {
        let mut state = match self.gesture.resize.take() {
            Some(state) => state,
            None => {
                let Some(size) = requested_size(desktop, id) else {
                    return;
                };
                self.gesture.target = Some(id);
                resize_state(desktop, id, size, [0; 2])
            }
        };
        let choose = self.drag.is_none();
        let grid = self.grid;
        if let Some(size) = state.motion(&mut self.window(id).placement, delta, grid, choose) {
            self.start_window(id, desktop, actions);
            actions.push(resize(id, size, true));
        }
        self.gesture.resize = Some(state);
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
        let delta = delta.map(|d| d / self.view.scale);
        let focused = self.focused(desktop);
        if mode != Mode::Resize {
            let movement = self.gesture.motion.advance(delta, self.grid);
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

    fn step(
        &mut self,
        mode: Mode,
        desktop: &DesktopView<'_>,
        axis: usize,
        direction: i8,
        actions: &mut Vec<Action>,
    ) {
        let focused = self.focused(desktop);
        if matches!(mode, Mode::Pan | Mode::Carry) {
            let mut delta = [0; 2];
            delta[axis] = i64::from(direction) * i64::from(self.grid[axis]);
            self.move_view(
                desktop,
                delta,
                focused.filter(|_| mode == Mode::Carry),
                actions,
            );
        } else if mode == Mode::Resize
            && let Some(id) = focused
        {
            let Some(size) = self
                .gesture
                .resize
                .as_ref()
                .map(|r| r.size)
                .or_else(|| requested_size(desktop, id))
            else {
                return;
            };
            let mut r = resize_state(desktop, id, size, [1, 1]);
            let grid = self.grid[axis];
            let movement = i64::from(direction) * i64::from(grid);
            r.step(&mut self.window(id).placement, axis, movement, grid);
            // Keyboard steps use the top-left anchor without changing mouse direction or remainder.
            let was_resizing = self.gesture.resize.as_mut().is_some_and(|mouse| {
                mouse.size = r.size;
                std::mem::take(&mut mouse.active)
            });
            if r.active || was_resizing {
                self.start_window(id, desktop, actions);
                actions.push(resize(id, r.size, false));
            }
        }
    }
}

fn requested_size(desktop: &DesktopView<'_>, id: WindowId) -> Option<[u32; 2]> {
    let committed = desktop.window(id)?.size?;
    Some(desktop.pending_size(id).unwrap_or(committed))
}

fn resize_state(desktop: &DesktopView<'_>, id: WindowId, size: [u32; 2], edges: [i8; 2]) -> Resize {
    let mut limits = desktop.size_limits(id).unwrap();
    for i in 0..2 {
        let [min, max] = limits[i];
        limits[i][1] = desktop.output_size[i].max(size[i]).clamp(min, max);
    }
    Resize::new(size, limits, edges)
}

fn resize(id: WindowId, size: [u32; 2], resizing: bool) -> Action {
    Action::Configure(
        id,
        ConfigureRequest {
            size: Some(size),
            resizing: Some(resizing),
            ..Default::default()
        },
    )
}

impl WindowManager for AxialWm {
    fn management_state(&self, desktop: &DesktopView) -> axial_management::State {
        self.snapshot(desktop)
    }

    fn apply_plan(&mut self, desktop: &DesktopView, plan: &axial_management::Plan) -> Vec<Action> {
        self.apply(desktop, plan)
    }

    fn switch_viewport(&mut self, camera: Camera) -> Option<Camera> {
        if self.bindings.mod_held() || self.drag.is_some() {
            return None;
        }
        self.view_motion = None;
        for window in &mut self.windows {
            window.motion = None;
        }
        Some(self.view.switch_camera(camera))
    }

    fn shaders(&self) -> &[ShaderSource] {
        &[FADE_SHADER, GRID_SHADER]
    }

    fn update(&mut self, desktop: &DesktopView<'_>, event: Event) -> WmResponse {
        let mut response = WmResponse::default();
        let actions = &mut response.actions;
        if self.drag.is_none()
            && self.gesture.target.is_some()
            && self.gesture.target != desktop.focused_window
        {
            self.finish(desktop, actions);
        }
        let view = self.view;
        match event {
            Event::WorkAreaChanged => {
                let size = work_area(desktop, false).1;
                for window in &self.windows {
                    if window.maximized && !window.fullscreen && desktop.window(window.id).is_some()
                    {
                        actions.push(Action::Configure(
                            window.id,
                            ConfigureRequest {
                                size: Some(size),
                                ..Default::default()
                            },
                        ));
                    }
                }
            }
            // Let the first XDG configure give the client its preferred size.
            Event::WindowCreated(id) => self.windows.push(Window::new(id)),
            Event::WindowMapped(id) => {
                let size = desktop.window(id).unwrap().size.unwrap();
                let ([x, y], output) = work_area(desktop, false);
                let mut camera = view.camera();
                geometry::pan(&mut camera, [x, y].map(|n| f64::from(n) / view.scale));
                let scale = fit(output, size).min(1.);
                let cascade = if desktop.parent(id).is_some() {
                    0
                } else {
                    (self.windows.len() - 1) % 6
                };
                let anchor = centered(camera, output, size, scale, cascade, self.grid);
                let window = self.window(id);
                window.placement = Placement {
                    anchor,
                    fraction: [0.; 2],
                    far_edge: [false; 2],
                    scale,
                };
                self.show(id, desktop, actions);
            }
            Event::WindowUnmapped(id) | Event::WindowDestroyed(id) => {
                if self.gesture.target == Some(id) {
                    self.finish(desktop, actions);
                }
                if matches!(event, Event::WindowDestroyed(_)) {
                    self.windows.retain(|w| w.id != id);
                } else {
                    *self.window(id) = Window::new(id);
                }
                actions.push(Action::Focus(self.top(desktop, false)));
            }
            Event::WindowCloseRequested(id) => actions.push(Action::Close(id)),
            Event::WindowMinimizeRequested(id) => {
                if !self.window(id).minimized {
                    self.hide(id, desktop, actions);
                }
            }
            Event::WindowRestoreRequested(id) => {
                if self.window(id).minimized {
                    self.start_window(id, desktop, actions);
                    self.window(id).minimized = false;
                    actions.push(Action::Minimized(id, false));
                }
            }
            Event::WindowActivateRequested(id) => {
                self.finish(desktop, actions);
                self.show(id, desktop, actions);
                if !self.window(id).fills() {
                    let placement = self.window(id).placement;
                    let size = requested_size(desktop, id).unwrap();
                    let (origin, fraction) = placement.origin(size);
                    let (offset, area) = work_area(desktop, false);
                    self.start_view(desktop);
                    let camera = &mut self.view.normal;
                    camera.origin = origin;
                    camera.fractional_offset = fraction;
                    geometry::pan(
                        camera,
                        [0, 1].map(|i| {
                            (f64::from(size[i]) * placement.scale - f64::from(area[i])) / 2.
                                - f64::from(offset[i])
                        }),
                    );
                    for i in 0..2 {
                        camera.origin[i] =
                            snap(camera.origin[i], camera.fractional_offset[i], self.grid[i]);
                    }
                    camera.fractional_offset = [0.; 2];
                }
            }
            Event::WindowStateRequested {
                window: id,
                maximized,
                fullscreen,
            } => {
                if self.gesture.target == Some(id) {
                    self.finish(desktop, actions);
                }
                self.start_window(id, desktop, actions);
                let window = self.window(id);
                let was_filling = window.fills();
                window.maximized = maximized.unwrap_or(window.maximized);
                window.fullscreen = fullscreen.unwrap_or(window.fullscreen);
                let size = if window.fills() {
                    if !was_filling {
                        window.restore_size = desktop.window(id).and_then(|w| w.size);
                    }
                    Some(work_area(desktop, window.fullscreen).1)
                } else {
                    window.restore_size.take()
                };
                actions.push(Action::Configure(
                    id,
                    ConfigureRequest {
                        size,
                        maximized,
                        fullscreen,
                        resizing: None,
                    },
                ));
            }
            Event::WindowMoveRequest {
                window,
                button,
                pointer,
            } => {
                self.start_drag(
                    desktop,
                    window,
                    ClientDrag {
                        button,
                        last: pointer,
                    },
                    None,
                    actions,
                );
            }
            Event::WindowResizeRequest {
                window,
                button,
                pointer,
                edges,
            } => {
                self.start_drag(
                    desktop,
                    window,
                    ClientDrag {
                        button,
                        last: pointer,
                    },
                    Some(edges),
                    actions,
                );
            }
            Event::KeyboardKey {
                repeat,
                key,
                pressed,
                grabbed,
            } => {
                let before = self.bindings.mode();
                let mod_before = self.bindings.mod_held();
                let (input, command) = self.bindings.key(key, pressed, grabbed);
                response.input = if input == InputDisposition::Consume
                    && command.as_ref().is_some_and(Command::repeatable)
                {
                    InputDisposition::Repeat
                } else if repeat {
                    return response;
                } else {
                    input
                };
                let after = self.bindings.mode();
                let held = self.bindings.mod_held();
                if held != mod_before {
                    self.start_view(desktop);
                    let scale = if held { self.animation.mod_zoom } else { 1. };
                    self.view.zoom_at(desktop.pointer_position, scale);
                    actions.push(Action::Redraw);
                }
                // A modifier change ends the current grid gesture. Keeping a
                // resize accumulator alive while the same keys switch to pan
                // can otherwise resume it against a later focus/size.
                if self.drag.is_none() && before != after {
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
                        self.start_view(desktop);
                        self.view = Viewport::default();
                        actions.push(Action::Redraw);
                    }
                    Some(Command::Step(mode, axis, direction)) => {
                        self.step(mode, desktop, axis, direction, actions);
                    }
                    None => {}
                }
            }
            Event::PointerMotion {
                position,
                delta,
                grabbed,
            } => {
                if let Some(drag) = self.drag {
                    if grabbed {
                        let world = [0, 1].map(|i| (position[i] - drag.last[i]) / self.view.scale);
                        self.drag = Some(ClientDrag {
                            last: position,
                            ..drag
                        });
                        let id = self.gesture.target.unwrap();
                        if self.gesture.resize.is_some() {
                            self.resize_motion(desktop, id, world, actions);
                        } else {
                            let movement = self.gesture.motion.advance(world, self.grid);
                            if movement != [0; 2] {
                                self.start_window(id, desktop, actions);
                                self.move_window(id, movement);
                            }
                        }
                        response.input = InputDisposition::Consume;
                    } else {
                        self.finish(desktop, actions);
                    }
                } else if !grabbed && let Some(mode) = self.bindings.mode() {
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
                if !pressed && self.drag.is_some_and(|d| d.button == button) {
                    self.finish(desktop, actions);
                    response.input = InputDisposition::Consume;
                } else if !grabbed
                    && pressed
                    && let Some(action) = self.bindings.button(button)
                {
                    self.custom(action, actions);
                    response.input = InputDisposition::Consume;
                } else if !grabbed && self.bindings.mode().is_some() {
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
            } if self.bindings.zoom() => {
                if self.drag.is_none() && vertical != 0. {
                    let scale = (view.scale * (-vertical * 0.01).exp()).clamp(0.05, 20.);
                    if scale != view.scale {
                        self.start_view(desktop);
                        self.view.zoom_at(desktop.pointer_position, scale);
                        actions.push(Action::Redraw);
                    }
                }
                response.input = InputDisposition::Consume;
            }
            _ => {}
        }
        response
    }

    fn layout(&self, desktop: &DesktopView<'_>, now: Instant) -> Layout {
        // Screen-space transitions and Mod guides belong to the active viewport.
        if let Some(camera) = desktop.viewport {
            let mut view = self.view;
            view.switch_camera(camera);
            let items = self
                .windows
                .iter()
                .filter(|w| !w.minimized)
                .filter_map(|w| w.target(desktop, view))
                .map(|(placement, _)| LayoutItem::Window(placement))
                .collect();
            return Layout {
                overview: None,
                camera,
                items,
                next_frame: false,
            };
        }
        let (camera, guides, mut next_frame) = self.view_at(now);
        let mut items = Vec::with_capacity(self.windows.len() + if guides > 0. { 5 } else { 0 });
        if guides > 0. && self.animation.grid_opacity > 0. {
            items.push(self.grid_guide(camera, desktop.output_size, guides));
        }
        for window in &self.windows {
            if let Some((placement, active)) =
                window.layout(desktop, self.view, self.animation, now)
            {
                items.push(LayoutItem::Window(placement));
                next_frame |= active;
            }
        }
        if guides > 0. {
            let opacity = (self.animation.grid_opacity + 0.28).min(1.) * guides;
            animation::viewport_frame(
                self.view.normal,
                camera,
                desktop.output_size,
                opacity,
                &mut items,
            );
        }
        Layout {
            overview: (guides > 0.).then_some(camera),
            camera: self.view.camera(),
            items,
            next_frame,
        }
    }
}

fn work_area(desktop: &DesktopView<'_>, fullscreen: bool) -> ([i32; 2], [u32; 2]) {
    let [x, y, w, h] = desktop.work_area;
    if fullscreen {
        ([0; 2], desktop.output_size)
    } else {
        ([x, y], [w.max(1) as u32, h.max(1) as u32])
    }
}

fn fit(output: [u32; 2], size: [u32; 2]) -> f64 {
    (f64::from(output[0]) / f64::from(size[0])).min(f64::from(output[1]) / f64::from(size[1]))
}

fn centered(
    camera: Camera,
    output: [u32; 2],
    size: [u32; 2],
    scale: f64,
    cascade: usize,
    grid: [u32; 2],
) -> [i64; 2] {
    [0, 1].map(|i| {
        let margin = (f64::from(output[i]) / camera.scale - f64::from(size[i]) * scale) / 2.;
        let offset = margin
            + (cascade as f64 * f64::from(grid[i])).min(margin.max(0.))
            + camera.fractional_offset[i];
        snap(
            camera.origin[i].saturating_add(offset.floor() as i64),
            offset - offset.floor(),
            grid[i],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::{pan, zoom};

    #[test]
    fn zoom_keeps_the_world_point_under_the_cursor_even_far_from_zero() {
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
        assert!((cursor[1] - 200.25).abs() < 1e-8);
        zoom(&mut camera, cursor, 2.75);
        let after = camera.screen_position(point, [0.; 2]);
        for i in 0..2 {
            assert!((cursor[i] - after[i]).abs() < 1e-8);
        }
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

    #[test]
    fn top_left_resize_anchors_the_committed_content_until_the_client_responds() {
        let mut p = Placement {
            anchor: [100, 200],
            fraction: [0.; 2],
            far_edge: [false; 2],
            scale: 0.5,
        };
        p.anchor_resize([400, 240], [-1, -1]);
        assert_eq!(p.origin([400, 240]).0, [100, 200]);
        assert_eq!(p.origin([81, 41]), ([259, 299], [0.5, 0.5]));
        assert_eq!(p.origin([80, 40]).0, [260, 300]);
        p.anchor_resize([80, 40], [1, 0]);
        assert_eq!(p.origin([180, 40]).0, [260, 300]);
    }
}
