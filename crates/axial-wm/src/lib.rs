mod bindings;
mod geometry;
mod keys;

use bindings::{Bindings, Command, Mode};
use geometry::{GridMotion, Placement, Resize, snap, zoom};
use std::{
    ffi::OsString,
    time::{Duration, Instant},
};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Effect, Event, InputDisposition, Layout,
    LayoutItem, PULSE_SHADER, ShaderId, ShaderSource, WindowId, WindowManager, WindowPlacement,
    WmResponse,
};

pub const DEFAULT_GRID: [u32; 2] = [128, 128];
const LEFT: u32 = 0x110;
const OPEN_TIME: Duration = Duration::from_millis(180);

pub use bindings::Shortcuts;

struct Window {
    id: WindowId,
    placement: Placement,
    minimized: bool,
    maximized: bool,
    fullscreen: bool,
    restore_size: Option<[u32; 2]>,
    opened: Option<Instant>,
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
            minimized: false,
            maximized: false,
            fullscreen: false,
            restore_size: None,
            opened: None,
        }
    }

    fn fills(&self) -> bool {
        self.maximized || self.fullscreen
    }

    fn show(&mut self) {
        self.minimized = false;
        self.opened = Some(Instant::now());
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
    camera: Camera,
    bindings: Bindings,
    terminal: Vec<OsString>,
    grid: [u32; 2],
    gesture: Gesture,
    drag: Option<ClientDrag>,
}

impl AxialWm {
    pub fn new(
        shortcuts: Shortcuts,
        grid: [u32; 2],
        terminal: Vec<String>,
    ) -> Result<Self, String> {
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
            camera: Camera::default(),
            bindings: Bindings::new(shortcuts)?,
            terminal: terminal.into_iter().map(Into::into).collect(),
            grid,
            gesture: Gesture::default(),
            drag: None,
        })
    }

    fn window(&mut self, id: WindowId) -> &mut Window {
        self.windows
            .iter_mut()
            .find(|w| w.id == id)
            .expect("live WM window")
    }

    fn raise(&mut self, id: WindowId, actions: &mut Vec<Action>) {
        let index = self.windows.iter().position(|w| w.id == id).unwrap();
        if index + 1 != self.windows.len() {
            self.windows[index..].rotate_left(1);
            actions.push(Action::Redraw);
        }
        actions.push(Action::Focus(Some(id)));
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
        self.window(id).minimized = true;
        actions.extend([Action::Focus(self.top(desktop, false)), Action::Redraw]);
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
        self.window(id).opened = None;
        if let Some(edges) = edges {
            self.window(id).placement.anchor_resize(size, edges);
            self.gesture.resize = Some(resize_state(desktop, id, size, edges));
            actions.push(resize(id, size, true));
        }
        self.gesture.target = Some(id);
        self.drag = Some(drag);
        self.raise(id, actions);
    }

    fn finish(&mut self, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        let gesture = std::mem::take(&mut self.gesture);
        self.drag = None;
        if let (Some(id), Some(r)) = (gesture.target, gesture.resize)
            && desktop.window(id).is_some_and(|w| w.mapped)
        {
            let grid = self.grid;
            let size = r.finish(grid);
            let moved = [0, 1].map(|i| r.edges[i] < 0 && r.changed(i));
            if moved.contains(&true) {
                self.window(id).placement.snap(size, grid, moved);
                actions.push(Action::Redraw);
            }
            actions.push(resize(id, size, false));
        }
    }

    fn move_window(&mut self, id: WindowId, delta: [i64; 2]) {
        let w = self.window(id);
        w.opened = None;
        for (anchor, d) in w.placement.anchor.iter_mut().zip(delta) {
            *anchor = anchor.saturating_add(d);
        }
    }

    fn move_view(&mut self, delta: [i64; 2], carry: Option<WindowId>, actions: &mut Vec<Action>) {
        if delta == [0; 2] {
            return;
        }
        for (origin, d) in self.camera.origin.iter_mut().zip(delta) {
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
        let window = self.window(id);
        window.opened = None;
        if let Some(size) = state.motion(&mut window.placement, delta, choose) {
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
        let delta = delta.map(|d| d / self.camera.scale);
        let focused = self.focused(desktop);
        if mode != Mode::Resize {
            let movement = self.gesture.motion.advance(delta, self.grid);
            self.move_view(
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
            self.move_view(delta, focused.filter(|_| mode == Mode::Carry), actions);
        } else if mode == Mode::Resize
            && let Some(id) = focused
        {
            let Some(size) = self
                .gesture
                .resize
                .as_ref()
                .map(Resize::size)
                .or_else(|| requested_size(desktop, id))
            else {
                return;
            };
            let r = resize_state(desktop, id, size, [1, 1]);
            let next = r.keyboard(axis, direction, self.grid[axis]);
            if next != size || self.gesture.resize.is_some() {
                self.gesture.resize = None;
                let w = self.window(id);
                w.opened = None;
                w.placement.anchor_resize(size, [1, 1]);
                actions.push(resize(id, next, false));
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
    fn shaders(&self) -> &[ShaderSource] {
        &[PULSE_SHADER]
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
        let camera = self.camera;
        match event {
            // Let the first XDG configure give the client its preferred size.
            Event::WindowCreated(id) => self.windows.push(Window::new(id)),
            Event::WindowMapped(id) => {
                let size = desktop.window(id).unwrap().size.unwrap();
                let output = desktop.output_size;
                let scale = fit(output, size).min(1.);
                let cascade = (self.windows.len() - 1) % 6;
                let anchor = centered(camera, output, size, scale, cascade, self.grid);
                let window = self.window(id);
                window.placement = Placement {
                    anchor,
                    fraction: [0.; 2],
                    far_edge: [false; 2],
                    scale,
                };
                window.show();
                self.raise(id, actions);
                actions.push(Action::Redraw);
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
            Event::WindowMinimizeRequested(id) => self.hide(id, desktop, actions),
            Event::WindowStateRequested {
                window: id,
                maximized,
                fullscreen,
            } => {
                if self.gesture.target == Some(id) {
                    self.finish(desktop, actions);
                }
                let window = self.window(id);
                let was_filling = window.fills();
                window.maximized = maximized.unwrap_or(window.maximized);
                window.fullscreen = fullscreen.unwrap_or(window.fullscreen);
                let size = if window.fills() {
                    if !was_filling {
                        window.restore_size = desktop.window(id).and_then(|w| w.size);
                    }
                    Some(desktop.output_size)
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
                actions.push(Action::Redraw);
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
                key,
                pressed,
                grabbed,
            } => {
                let before = self.bindings.mode();
                let (input, command) = self.bindings.key(key, pressed, grabbed);
                response.input = input;
                let after = self.bindings.mode();
                if self.drag.is_none() && before != after {
                    self.gesture.motion = GridMotion::default();
                    if after.is_none() {
                        self.finish(desktop, actions);
                    }
                }
                match command {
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
                            self.window(id).show();
                            self.raise(id, actions);
                            actions.push(Action::Redraw);
                        }
                    }
                    Some(Command::ResetView) => {
                        self.finish(desktop, actions);
                        self.camera = Camera::default();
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
                        let world =
                            [0, 1].map(|i| (position[i] - drag.last[i]) / self.camera.scale);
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
                                self.move_window(id, movement);
                                actions.push(Action::Redraw);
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
                } else if !grabbed && self.bindings.mode().is_some() {
                    response.input = InputDisposition::Consume;
                } else if !grabbed
                    && pressed
                    && button == LEFT
                    && let Some(id) = window
                {
                    self.raise(id, actions);
                }
            }
            Event::PointerAxis {
                vertical,
                grabbed: false,
                ..
            } if self.bindings.zoom() => {
                if self.drag.is_none() && vertical != 0. {
                    let scale = (camera.scale * (-vertical * 0.01).exp()).clamp(0.05, 20.);
                    zoom(&mut self.camera, desktop.pointer_position, scale);
                    actions.push(Action::Redraw);
                }
                response.input = InputDisposition::Consume;
            }
            _ => {}
        }
        response
    }

    fn layout(&self, desktop: &DesktopView<'_>, now: Instant) -> Layout {
        let mut next_frame = false;
        let output = desktop.output_size;
        let mut items = Vec::new();
        for window in self.windows.iter().filter(|w| !w.minimized) {
            let Some(size) = desktop.window(window.id).and_then(|w| w.size) else {
                continue;
            };
            let (origin, fractional_offset, scale) = if window.fills() {
                (
                    self.camera.origin,
                    self.camera.fractional_offset,
                    fit(output, size) / self.camera.scale,
                )
            } else {
                let (origin, fraction) = window.placement.origin(size);
                (origin, fraction, window.placement.scale)
            };
            let (scale, effect, animate) = opening(window.opened, now, scale);
            if animate {
                let position = self.camera.screen_position(origin, fractional_offset);
                next_frame |= [0, 1].into_iter().all(|i| {
                    position[i] < f64::from(output[i])
                        && position[i] + f64::from(size[i]) * scale * self.camera.scale > 0.
                });
            }
            items.push(LayoutItem::Window(WindowPlacement {
                window: window.id,
                origin,
                fractional_offset,
                scale,
                effect,
            }));
        }
        Layout {
            camera: self.camera,
            items,
            next_frame,
        }
    }
}

fn opening(start: Option<Instant>, now: Instant, scale: f64) -> (f64, Effect, bool) {
    let Some(elapsed) = start
        .map(|t| now.saturating_duration_since(t))
        .filter(|t| *t < OPEN_TIME)
    else {
        return (scale, Effect::default(), false);
    };
    let t = elapsed.as_secs_f64() / OPEN_TIME.as_secs_f64();
    let effect = Effect {
        shader: ShaderId::custom(0),
        parameters: [t as f32, 0., 0., 0.],
        ..Effect::default()
    };
    (scale * (0.84 + 0.16 * t), effect, true)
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
    use geometry::pan;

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
    fn grid_steps_at_double_zoom_preserve_the_zoom_anchor_and_do_not_redraw_between_steps() {
        let mut wm = AxialWm::new(Shortcuts::default(), DEFAULT_GRID, vec!["test".into()]).unwrap();
        wm.camera.scale = 2.;
        wm.camera.fractional_offset = [0.5, 0.25];
        let mut actions = Vec::new();
        for _ in 0..257 {
            let delta = wm
                .gesture
                .motion
                .advance([1. / wm.camera.scale, 0.], wm.grid);
            wm.move_view(delta, None, &mut actions);
        }
        assert_eq!(wm.camera.origin, [128, 0]);
        assert_eq!(wm.camera.fractional_offset, [0.5, 0.25]);
        assert_eq!(actions.len(), 1);
        pan(&mut wm.camera, [i64::MAX as f64, i64::MIN as f64]);
        assert_eq!(wm.camera.origin, [i64::MAX, i64::MIN]);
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

    #[test]
    fn opening_draws_its_exact_final_state_then_stops() {
        let start = Instant::now();
        let last = start + OPEN_TIME;
        let (scale, effect, active) = opening(Some(start), last - Duration::from_millis(1), 2.);
        assert!(active && scale < 2. && effect.parameters[0] < 1.);
        let (scale, effect, active) = opening(Some(start), last, 2.);
        assert!(!active);
        assert_eq!(scale, 2.);
        assert_eq!(effect.shader, ShaderId::DEFAULT);
    }
}
