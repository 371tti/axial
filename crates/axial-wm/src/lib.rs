use std::time::{Duration, Instant};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Effect, Event, InputDisposition, Layout,
    LayoutItem, PULSE_SHADER, ShaderId, ShaderSource, WindowId, WindowManager, WindowPlacement,
    WmResponse,
};

const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;
const MIDDLE: u32 = 0x112;
// Smithay reports XKB keycodes (evdev + 8).
const SUPER_LEFT: u32 = 133;
const SUPER_RIGHT: u32 = 134;
const KEY_Q: u32 = 24;
const KEY_TAB: u32 = 23;
const KEY_H: u32 = 43;
const KEY_0: u32 = 19;
const OPEN_TIME: Duration = Duration::from_millis(180);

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

// The opposite edge stays fixed throughout an asynchronous resize. Derive the
// origin from the committed geometry, even when the last commit arrives late.
#[derive(Clone, Copy)]
struct Placement {
    anchor: [i64; 2],
    far_edge: [bool; 2],
    scale: f64,
}

impl Placement {
    fn origin(self, size: [u32; 2]) -> [i64; 2] {
        [0, 1].map(|i| {
            if self.far_edge[i] {
                self.anchor[i].saturating_sub((f64::from(size[i]) * self.scale).round() as i64)
            } else {
                self.anchor[i]
            }
        })
    }

    fn anchor_resize(&mut self, size: [u32; 2], edges: [i8; 2]) {
        let origin = self.origin(size);
        self.far_edge = edges.map(|edge| edge < 0);
        self.anchor = [0, 1].map(|i| {
            if self.far_edge[i] {
                origin[i].saturating_add((f64::from(size[i]) * self.scale).round() as i64)
            } else {
                origin[i]
            }
        });
    }
}

#[derive(Clone, Copy)]
struct Drag {
    start: [f64; 2],
    button: u32,
    client_grab: bool,
    camera: Camera,
    kind: DragKind,
}

#[derive(Clone, Copy)]
enum DragKind {
    Pan,
    Move {
        id: WindowId,
        anchor: [i64; 2],
    },
    Resize {
        id: WindowId,
        start_size: [u32; 2],
        configured_size: [u32; 2],
        edges: [i8; 2],
        limits: [[u32; 2]; 2],
    },
}

impl Drag {
    fn window(self) -> Option<WindowId> {
        match self.kind {
            DragKind::Pan => None,
            DragKind::Move { id, .. } | DragKind::Resize { id, .. } => Some(id),
        }
    }

    fn delta(self, position: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|i| (position[i] - self.start[i]) / self.camera.scale)
    }
}

#[derive(Default)]
pub struct AxialWm {
    // Placement and stacking order (back to front) have one owner.
    windows: Vec<Window>,
    camera: Camera,
    super_keys: u8,
    drag: Option<Drag>,
}

impl AxialWm {
    pub fn new() -> Self {
        Self::default()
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
        if self.drag.and_then(Drag::window) == Some(id) {
            self.finish_drag(actions);
        }
        self.window(id).minimized = true;
        actions.extend([Action::Focus(self.top(desktop, false)), Action::Redraw]);
    }

    fn start_drag(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        mut drag: Drag,
        edges: Option<[i8; 2]>,
        actions: &mut Vec<Action>,
    ) {
        let Some(size) = desktop.window(id).and_then(|w| w.size) else {
            return;
        };
        if self.drag.is_some() {
            return;
        }
        let window = self.window(id);
        if window.minimized || window.fills() {
            return;
        }
        window.opened = None;
        drag.kind = if let Some(edges) = edges {
            window.placement.anchor_resize(size, edges);
            actions.push(resize(id, size, true));
            let mut limits = desktop.size_limits(id).unwrap();
            for i in 0..2 {
                let [min, max] = limits[i];
                limits[i][1] = desktop.output_size[i].max(size[i]).clamp(min, max);
            }
            DragKind::Resize {
                id,
                start_size: size,
                configured_size: size,
                edges,
                limits,
            }
        } else {
            DragKind::Move {
                id,
                anchor: window.placement.anchor,
            }
        };
        self.drag = Some(drag);
        self.raise(id, actions);
    }

    fn finish_drag(&mut self, actions: &mut Vec<Action>) {
        if let Some(Drag {
            kind:
                DragKind::Resize {
                    id,
                    configured_size,
                    ..
                },
            ..
        }) = self.drag.take()
        {
            actions.push(resize(id, configured_size, false));
        }
    }

    fn motion(&mut self, mut drag: Drag, position: [f64; 2], actions: &mut Vec<Action>) -> Drag {
        let delta = drag.delta(position);
        match drag.kind {
            DragKind::Pan => {
                self.camera = drag.camera;
                pan(&mut self.camera, delta.map(|d| -d));
            }
            DragKind::Move { id, anchor } => {
                self.window(id).placement.anchor =
                    [0, 1].map(|i| anchor[i].saturating_add(delta[i].round() as i64));
            }
            DragKind::Resize {
                id,
                start_size,
                ref mut configured_size,
                edges,
                limits,
            } => {
                let scale = self.window(id).placement.scale;
                let size = [0, 1].map(|i| {
                    let [min, max] = limits[i];
                    let n = f64::from(start_size[i]) + delta[i] * f64::from(edges[i]) / scale;
                    (n.round() as u32).clamp(min, max)
                });
                if size != *configured_size {
                    actions.push(resize(id, size, true));
                    *configured_size = size;
                }
                return drag;
            }
        }
        actions.push(Action::Redraw);
        drag
    }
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
        let super_down = self.super_keys != 0;
        let camera = self.camera;
        let drag = |button, start, client_grab| Drag {
            start,
            button,
            client_grab,
            camera,
            kind: DragKind::Pan,
        };
        match event {
            // Let the first XDG configure give the client its preferred size.
            Event::WindowCreated(id) => self.windows.push(Window::new(id)),
            Event::WindowMapped(id) => {
                let size = desktop.window(id).unwrap().size.unwrap();
                let output = desktop.output_size;
                let scale = fit(output, size).min(1.);
                let cascade = (self.windows.len() - 1) % 6;
                let window = self.window(id);
                window.placement = Placement {
                    anchor: centered(camera, output, size, scale, cascade as f64 * 28.),
                    far_edge: [false; 2],
                    scale,
                };
                window.show();
                self.raise(id, actions);
                actions.push(Action::Redraw);
            }
            Event::WindowUnmapped(id) | Event::WindowDestroyed(id) => {
                if self.drag.and_then(Drag::window) == Some(id) {
                    self.drag = None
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
                if self.drag.and_then(Drag::window) == Some(id) {
                    self.finish_drag(actions);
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
                self.start_drag(desktop, window, drag(button, pointer, true), None, actions);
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
                    drag(button, pointer, true),
                    Some(edges),
                    actions,
                );
            }
            Event::KeyboardKey {
                key: key @ (SUPER_LEFT | SUPER_RIGHT),
                pressed,
                grabbed,
            } => {
                let bit = 1 << (key - SUPER_LEFT);
                if pressed {
                    self.super_keys |= bit
                } else {
                    self.super_keys &= !bit
                }
                if !grabbed {
                    response.input = InputDisposition::Consume
                }
            }
            Event::KeyboardKey {
                key,
                pressed: true,
                grabbed: false,
            } if super_down => {
                match key {
                    KEY_Q | KEY_H => {
                        if let Some(id) = self.top(desktop, false) {
                            if key == KEY_Q {
                                actions.push(Action::Close(id));
                            } else {
                                self.hide(id, desktop, actions);
                            }
                        }
                    }
                    KEY_TAB => {
                        if let Some(id) = self.top(desktop, true) {
                            self.window(id).show();
                            self.raise(id, actions);
                            actions.push(Action::Redraw);
                        }
                    }
                    KEY_0 => {
                        self.finish_drag(actions);
                        self.camera = Camera::default();
                        actions.push(Action::Redraw);
                    }
                    _ => return response,
                }
                response.input = InputDisposition::Consume;
            }
            Event::PointerMotion {
                position, grabbed, ..
            } => {
                if let Some(drag) = self.drag {
                    if drag.client_grab == grabbed {
                        self.drag = Some(self.motion(drag, position, actions));
                        response.input = InputDisposition::Consume;
                    } else {
                        self.finish_drag(actions);
                    }
                }
            }
            Event::PointerButton {
                button,
                pressed: false,
                ..
            } => {
                if self.drag.is_some_and(|d| d.button == button) {
                    self.finish_drag(actions);
                    response.input = InputDisposition::Consume;
                }
            }
            Event::PointerButton {
                button,
                window,
                grabbed: false,
                ..
            } => {
                let drag = drag(button, desktop.pointer_position, false);
                if let Some(active) = self.drag {
                    if !active.client_grab {
                        response.input = InputDisposition::Consume
                    }
                } else if super_down && button == MIDDLE {
                    self.drag = Some(drag);
                    response.input = InputDisposition::Consume;
                } else if super_down && matches!(button, LEFT | RIGHT) {
                    if let Some(id) = window {
                        self.start_drag(
                            desktop,
                            id,
                            drag,
                            (button == RIGHT).then_some([1, 1]),
                            actions,
                        );
                    }
                    response.input = InputDisposition::Consume;
                } else if button == LEFT
                    && let Some(id) = window
                {
                    self.raise(id, actions);
                }
            }
            Event::PointerAxis {
                horizontal,
                vertical,
                grabbed: false,
                ..
            } if super_down => {
                if self.drag.is_none() && (horizontal != 0. || vertical != 0.) {
                    let scale = (camera.scale * (-vertical * 0.01).exp()).clamp(0.05, 20.);
                    zoom(&mut self.camera, desktop.pointer_position, scale);
                    pan(&mut self.camera, [horizontal / scale, 0.]);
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
            let (origin, scale) = if window.fills() {
                (self.camera.origin, fit(output, size) / self.camera.scale)
            } else {
                (window.placement.origin(size), window.placement.scale)
            };
            let (scale, effect, animate) = opening(window.opened, now, scale);
            if animate {
                let position = self.camera.screen_position(origin);
                next_frame |= [0, 1].into_iter().all(|i| {
                    position[i] < f64::from(output[i])
                        && position[i] + f64::from(size[i]) * scale * self.camera.scale > 0.
                });
            }
            items.push(LayoutItem::Window(WindowPlacement {
                window: window.id,
                origin,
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
    cascade: f64,
) -> [i64; 2] {
    [0, 1].map(|i| {
        let margin = (f64::from(output[i]) / camera.scale - f64::from(size[i]) * scale) / 2.;
        let offset =
            margin + (cascade / camera.scale).min(margin.max(0.)) + camera.fractional_offset[i];
        camera.origin[i].saturating_add(offset.round() as i64)
    })
}

fn pan(camera: &mut Camera, delta: [f64; 2]) {
    for (i, d) in delta.into_iter().enumerate() {
        let amount = camera.fractional_offset[i] + d;
        let whole = amount.floor();
        let next = i128::from(camera.origin[i]) + whole as i128;
        camera.origin[i] = next.clamp(i64::MIN.into(), i64::MAX.into()) as i64;
        camera.fractional_offset[i] = if next == i128::from(camera.origin[i]) {
            amount - whole
        } else {
            0.
        };
    }
}

fn zoom(camera: &mut Camera, cursor: [f64; 2], scale: f64) {
    let factor = camera.scale.recip() - scale.recip();
    pan(camera, cursor.map(|p| p * factor));
    camera.scale = scale;
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let cursor = camera.screen_position(point);
        assert!((cursor[0] - 398.75).abs() < 1e-8);
        assert!((cursor[1] - 200.25).abs() < 1e-8);
        zoom(&mut camera, cursor, 2.75);
        let after = camera.screen_position(point);
        for i in 0..2 {
            assert!((cursor[i] - after[i]).abs() < 1e-8);
        }
    }

    #[test]
    fn panning_at_double_zoom_tracks_pointer_without_accumulating_roundoff() {
        let mut wm = AxialWm::new();
        wm.camera.scale = 2.;
        let drag = Drag {
            start: [30., 50.],
            camera: wm.camera,
            button: MIDDLE,
            client_grab: false,
            kind: DragKind::Pan,
        };
        for i in 0..=100 {
            wm.motion(drag, [30. + f64::from(i) / 10., 39.], &mut Vec::new());
        }
        assert_eq!(wm.camera.screen_position([15, 25]), [40., 39.]);
        pan(&mut wm.camera, [i64::MIN as f64, i64::MAX as f64]);
        assert_eq!(wm.camera.origin, [i64::MIN, i64::MAX]);
    }

    #[test]
    fn top_left_resize_anchors_the_committed_content_until_the_client_responds() {
        let mut p = Placement {
            anchor: [100, 200],
            far_edge: [false; 2],
            scale: 0.5,
        };
        p.anchor_resize([400, 240], [-1, -1]);
        assert_eq!(p.origin([400, 240]), [100, 200]);
        assert_eq!(p.origin([80, 40]), [260, 300]);
        p.anchor_resize([80, 40], [1, 0]);
        assert_eq!(p.origin([180, 40]), [260, 300]);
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
