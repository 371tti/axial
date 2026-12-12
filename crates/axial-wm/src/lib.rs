use std::time::{Duration, Instant};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Effect, Event, InputDisposition, Layout,
    LayoutItem, PULSE_SHADER, ShaderId, ShaderSource, WindowId, WindowManager, WindowPlacement,
    WmResponse,
};

const SHADERS: [ShaderSource; 1] = [PULSE_SHADER];
const MOVE_BUTTON: u32 = 0x110;
const RESIZE_BUTTON: u32 = 0x111;
const PAN_BUTTON: u32 = 0x112;
// Smithay forwards XKB keycodes (evdev code + 8).
const SUPER_LEFT: u32 = 133;
const SUPER_RIGHT: u32 = 134;
// Super+Q closes, Super+H minimizes, Super+Tab restores, and Super+0 resets view.
const KEY_Q: u32 = 24;
const KEY_TAB: u32 = 23;
const KEY_H: u32 = 43;
const KEY_0: u32 = 19;
const ANIMATION_TIME: Duration = Duration::from_millis(180);

#[derive(Clone, Copy)]
enum Drag {
    Move {
        window: WindowId,
        button: u32,
        pointer: [f64; 2],
        origin: [i64; 2],
        scale: f64,
        grabbed: bool,
    },
    Resize {
        window: WindowId,
        button: u32,
        pointer: [f64; 2],
        size: [u32; 2],
        origin: [i64; 2],
        scale: f64,
        edges: [i8; 2],
        grabbed: bool,
    },
    Pan {
        button: u32,
        pointer: [f64; 2],
        camera: Camera,
    },
}

impl Drag {
    fn button(self) -> u32 {
        match self {
            Self::Move { button, .. } | Self::Resize { button, .. } | Self::Pan { button, .. } => {
                button
            }
        }
    }

    fn grabbed(self) -> bool {
        match self {
            Self::Move { grabbed, .. } | Self::Resize { grabbed, .. } => grabbed,
            Self::Pan { .. } => false,
        }
    }
}

struct WindowState {
    id: WindowId,
    origin: [i64; 2],
    has_mapped: bool,
    minimized: bool,
    maximized: bool,
    fullscreen: bool,
    restore_origin: Option<[i64; 2]>,
    restore_size: Option<[u32; 2]>,
    animation: Option<Instant>,
}

pub struct AxialWm {
    // This vector owns both window placement and bottom-to-top stacking order.
    windows: Vec<WindowState>,
    camera: Camera,
    pointer: [f64; 2],
    super_keys: u8,
    shortcut_keys: u8,
    drag: Option<Drag>,
}

impl Default for AxialWm {
    fn default() -> Self {
        Self::new()
    }
}

impl AxialWm {
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
            camera: Camera {
                origin: [0, 0],
                fractional_offset: [0.0; 2],
                scale: 1.0,
            },
            pointer: [0.0; 2],
            super_keys: 0,
            shortcut_keys: 0,
            drag: None,
        }
    }

    fn state(&self, id: WindowId) -> Option<&WindowState> {
        self.windows.iter().find(|window| window.id == id)
    }

    fn state_mut(&mut self, id: WindowId) -> Option<&mut WindowState> {
        self.windows.iter_mut().find(|window| window.id == id)
    }

    fn raise(&mut self, id: WindowId, now: Instant) -> bool {
        let Some(index) = self.windows.iter().position(|window| window.id == id) else {
            return false;
        };
        if index + 1 == self.windows.len() {
            return false;
        }
        let mut window = self.windows.remove(index);
        window.animation = Some(now);
        self.windows.push(window);
        true
    }

    fn cancel_window_drag(&mut self, id: WindowId) -> Option<Action> {
        match self.drag {
            Some(Drag::Move { window, .. }) if window == id => self.drag = None,
            Some(Drag::Resize { window, .. }) if window == id => {
                self.drag = None;
                return Some(Self::resizing(id, false));
            }
            _ => {}
        }
        None
    }

    fn begin_window_drag(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        button: u32,
        pointer: [f64; 2],
        edges: Option<[i8; 2]>,
        grabbed: bool,
    ) -> Option<Vec<Action>> {
        let size = desktop.window(id)?.size?;
        let origin = self.state(id)?.origin;
        let scale = self.camera.scale * window_scale(desktop.output_size, size);
        self.raise(id, Instant::now());
        self.drag = Some(match edges {
            Some(edges) => Drag::Resize {
                window: id,
                button,
                pointer,
                size,
                origin,
                scale,
                edges,
                grabbed,
            },
            None => Drag::Move {
                window: id,
                button,
                pointer,
                origin,
                scale,
                grabbed,
            },
        });
        let mut actions = vec![Action::Focus(Some(id))];
        if edges.is_some() {
            actions.push(Self::resizing(id, true));
        }
        actions.push(Self::redraw());
        Some(actions)
    }

    fn release_drag(&mut self, button: u32) -> Option<Vec<Action>> {
        let drag = self.drag.filter(|drag| drag.button() == button)?;
        self.drag = None;
        match drag {
            Drag::Resize { window, .. } => {
                Some(vec![Self::resizing(window, false), Self::redraw()])
            }
            Drag::Move { .. } | Drag::Pan { .. } => Some(Vec::new()),
        }
    }

    fn drag_motion(&mut self, position: [f64; 2], grabbed: bool) -> Option<WmResponse> {
        if let Some(drag) = self.drag
            && drag.grabbed() != grabbed
        {
            self.drag = None;
            return Some(Self::forward(match drag {
                Drag::Resize { window, .. } => vec![Self::resizing(window, false), Self::redraw()],
                _ => Vec::new(),
            }));
        }

        let drag = self.drag?;
        match drag {
            Drag::Move {
                window,
                pointer,
                origin,
                scale,
                ..
            } => {
                if let Some(state) = self.state_mut(window) {
                    state.origin = move_origin(origin, pointer, position, scale);
                }
                Some(Self::consume(vec![Self::redraw()]))
            }
            Drag::Resize {
                window,
                pointer,
                size,
                origin,
                scale,
                edges,
                ..
            } => {
                let delta = [position[0] - pointer[0], position[1] - pointer[1]];
                let size = [
                    resize_axis(size[0], delta[0], scale, edges[0]),
                    resize_axis(size[1], delta[1], scale, edges[1]),
                ];
                let origin = [0, 1].map(|axis| {
                    if edges[axis] < 0 {
                        origin[axis].saturating_add(
                            (delta[axis] / scale)
                                .round()
                                .clamp(i64::MIN as f64, i64::MAX as f64)
                                as i64,
                        )
                    } else {
                        origin[axis]
                    }
                });
                if let Some(state) = self.state_mut(window) {
                    state.origin = origin;
                }
                Some(Self::consume(vec![
                    Action::Configure(
                        window,
                        ConfigureRequest {
                            size: Some(size),
                            resizing: Some(true),
                            ..Default::default()
                        },
                    ),
                    Self::redraw(),
                ]))
            }
            Drag::Pan {
                pointer, camera, ..
            } => {
                self.camera = camera;
                pan_camera(
                    &mut self.camera,
                    [pointer[0] - position[0], pointer[1] - position[1]],
                );
                Some(Self::consume(vec![Self::redraw()]))
            }
        }
    }

    fn top_mapped(&self, desktop: &DesktopView<'_>, except: Option<WindowId>) -> Option<WindowId> {
        self.windows
            .iter()
            .rev()
            .find(|window| {
                desktop.window(window.id).is_some_and(|view| view.mapped)
                    && !window.minimized
                    && Some(window.id) != except
            })
            .map(|window| window.id)
    }

    fn restore_minimized(&mut self, desktop: &DesktopView<'_>, now: Instant) -> Option<WindowId> {
        let window = self.windows.iter_mut().rev().find(|window| {
            desktop.window(window.id).is_some_and(|view| view.mapped) && window.minimized
        })?;
        window.minimized = false;
        window.animation = Some(now);
        let id = window.id;
        self.raise(id, now);
        Some(id)
    }

    fn minimize(&mut self, desktop: &DesktopView<'_>, id: WindowId) -> Vec<Action> {
        let Some(window) = self.state_mut(id) else {
            return Vec::new();
        };
        window.minimized = true;
        window.animation = None;
        let focus = self.top_mapped(desktop, Some(id));
        let mut actions = self.cancel_window_drag(id).into_iter().collect::<Vec<_>>();
        actions.extend([Action::Focus(focus), Self::redraw()]);
        actions
    }

    fn forward(actions: Vec<Action>) -> WmResponse {
        WmResponse {
            actions,
            ..Default::default()
        }
    }

    fn consume(actions: Vec<Action>) -> WmResponse {
        WmResponse {
            actions,
            input: InputDisposition::Consume,
        }
    }

    fn resizing(window: WindowId, resizing: bool) -> Action {
        Action::Configure(
            window,
            ConfigureRequest {
                resizing: Some(resizing),
                ..Default::default()
            },
        )
    }

    fn redraw() -> Action {
        Action::Redraw
    }
}

impl WindowManager for AxialWm {
    fn shaders(&self) -> &[ShaderSource] {
        &SHADERS
    }

    fn update(&mut self, desktop: &DesktopView<'_>, event: Event) -> WmResponse {
        match event {
            Event::WindowCreated(id) => {
                let cascade = self.windows.len() as f64 * 28.0;
                let size = [0, 1].map(|axis| {
                    (f64::from(desktop.output_size[axis]) * 0.72 / self.camera.scale)
                        .round()
                        .clamp(1.0, f64::from(u32::MAX)) as u32
                });
                let origin = centered_origin(self.camera, desktop.output_size, size, cascade);
                self.windows.push(WindowState {
                    id,
                    origin,
                    has_mapped: false,
                    minimized: false,
                    maximized: false,
                    fullscreen: false,
                    restore_origin: None,
                    restore_size: None,
                    animation: None,
                });
                Self::forward(vec![
                    Action::Configure(
                        id,
                        ConfigureRequest {
                            size: Some(size),
                            ..Default::default()
                        },
                    ),
                    Self::redraw(),
                ])
            }
            Event::WindowDestroyed(id) => {
                if matches!(self.drag, Some(Drag::Move { window, .. } | Drag::Resize { window, .. }) if window == id)
                {
                    self.drag = None;
                }
                self.windows.retain(|window| window.id != id);
                Self::forward(vec![
                    Action::Focus(self.top_mapped(desktop, None)),
                    Self::redraw(),
                ])
            }
            Event::WindowMapped(id) => {
                let camera = self.camera;
                let now = Instant::now();
                let size = desktop.window(id).and_then(|view| view.size);
                let cascade = self
                    .windows
                    .iter()
                    .position(|window| window.id == id)
                    .map_or(0.0, |index| index as f64 * 28.0);
                if let Some(window) = self.state_mut(id) {
                    window.minimized = false;
                    if !window.has_mapped {
                        if let Some(size) = size {
                            window.origin =
                                centered_origin(camera, desktop.output_size, size, cascade);
                        }
                        window.has_mapped = true;
                    }
                    window.animation = Some(now);
                    self.raise(id, now);
                    Self::forward(vec![Action::Focus(Some(id)), Self::redraw()])
                } else {
                    WmResponse::default()
                }
            }
            Event::WindowUnmapped(id) => {
                if let Some(window) = self.state_mut(id) {
                    window.minimized = false;
                    window.animation = None;
                }
                let focus = self.top_mapped(desktop, None);
                let mut actions = self.cancel_window_drag(id).into_iter().collect::<Vec<_>>();
                actions.push(Action::Focus(focus));
                actions.push(Self::redraw());
                Self::forward(actions)
            }
            Event::WindowMinimizeRequested(id) => Self::consume(self.minimize(desktop, id)),
            Event::WindowStateRequested {
                window,
                maximized,
                fullscreen,
            } => {
                let camera_origin = self.camera.origin;
                let current_size = desktop.window(window).and_then(|view| view.size);
                let Some(state) = self.state_mut(window) else {
                    return WmResponse::default();
                };
                let was_filling = state.maximized || state.fullscreen;
                if let Some(value) = maximized {
                    state.maximized = value;
                }
                if let Some(value) = fullscreen {
                    state.fullscreen = value;
                }
                let fills = state.maximized || state.fullscreen;
                if !was_filling && fills {
                    state.restore_origin = Some(state.origin);
                    state.restore_size = current_size;
                    state.origin = camera_origin;
                } else if was_filling
                    && !fills
                    && let Some(origin) = state.restore_origin.take()
                {
                    state.origin = origin;
                }
                let size = if fills {
                    Some(desktop.output_size)
                } else {
                    state.restore_size.take()
                };
                Self::consume(vec![
                    Action::Configure(
                        window,
                        ConfigureRequest {
                            size,
                            maximized,
                            fullscreen,
                            ..Default::default()
                        },
                    ),
                    Self::redraw(),
                ])
            }
            Event::WindowMoveRequest {
                window,
                button,
                pointer,
            } => self
                .begin_window_drag(desktop, window, button, pointer, None, true)
                .map_or_else(WmResponse::default, Self::consume),
            Event::WindowResizeRequest {
                window,
                button,
                pointer,
                edges,
            } => self
                .begin_window_drag(desktop, window, button, pointer, Some(edges), true)
                .map_or_else(WmResponse::default, Self::consume),
            Event::KeyboardKey {
                key,
                pressed,
                grabbed,
            } => {
                let super_bit = match key {
                    SUPER_LEFT => Some(1),
                    SUPER_RIGHT => Some(2),
                    _ => None,
                };
                if let Some(bit) = super_bit {
                    if pressed {
                        self.super_keys |= bit;
                    } else {
                        self.super_keys &= !bit;
                    }
                    return if grabbed {
                        WmResponse::default()
                    } else {
                        Self::consume(Vec::new())
                    };
                }
                let shortcut_bit = match key {
                    KEY_Q => Some(1),
                    KEY_H => Some(2),
                    KEY_TAB => Some(4),
                    KEY_0 => Some(8),
                    _ => None,
                };
                if !pressed {
                    let was_shortcut =
                        shortcut_bit.is_some_and(|bit| self.shortcut_keys & bit != 0);
                    if let Some(bit) = shortcut_bit {
                        self.shortcut_keys &= !bit;
                    }
                    return if was_shortcut && !grabbed {
                        Self::consume(Vec::new())
                    } else {
                        WmResponse::default()
                    };
                }
                if grabbed || self.super_keys == 0 {
                    return WmResponse::default();
                }
                let Some(bit) = shortcut_bit else {
                    return WmResponse::default();
                };
                if self.shortcut_keys & bit != 0 {
                    return Self::consume(Vec::new());
                }
                self.shortcut_keys |= bit;
                let now = Instant::now();
                match key {
                    KEY_Q => {
                        if let Some(id) = self.top_mapped(desktop, None) {
                            Self::consume(vec![Action::Close(id)])
                        } else {
                            Self::consume(Vec::new())
                        }
                    }
                    KEY_H => {
                        if let Some(id) = self.top_mapped(desktop, None) {
                            Self::consume(self.minimize(desktop, id))
                        } else {
                            Self::consume(Vec::new())
                        }
                    }
                    KEY_TAB => {
                        let restored = self.restore_minimized(desktop, now);
                        Self::consume(restored.map_or_else(Vec::new, |id| {
                            vec![Action::Focus(Some(id)), Self::redraw()]
                        }))
                    }
                    KEY_0 => {
                        self.camera = Camera {
                            origin: [0, 0],
                            fractional_offset: [0.0; 2],
                            scale: 1.0,
                        };
                        Self::consume(vec![Self::redraw()])
                    }
                    _ => WmResponse::default(),
                }
            }
            Event::PointerMotion {
                position, grabbed, ..
            } => {
                self.pointer = position;
                self.drag_motion(position, grabbed).unwrap_or_default()
            }
            Event::PointerButton {
                button,
                pressed,
                window,
                grabbed,
            } => {
                if !pressed {
                    if let Some(actions) = self.release_drag(button) {
                        return Self::consume(actions);
                    }
                    return WmResponse::default();
                }
                if grabbed {
                    return WmResponse::default();
                }
                if self.super_keys != 0 {
                    if button == PAN_BUTTON {
                        self.drag = Some(Drag::Pan {
                            button,
                            pointer: self.pointer,
                            camera: self.camera,
                        });
                        return Self::consume(vec![Self::redraw()]);
                    }
                    if let Some(id) = window {
                        let actions = match button {
                            MOVE_BUTTON => self.begin_window_drag(
                                desktop,
                                id,
                                button,
                                self.pointer,
                                None,
                                false,
                            ),
                            RESIZE_BUTTON => self.begin_window_drag(
                                desktop,
                                id,
                                button,
                                self.pointer,
                                Some([1, 1]),
                                false,
                            ),
                            _ => None,
                        };
                        if let Some(actions) = actions {
                            return Self::consume(actions);
                        }
                    }
                }
                if button == MOVE_BUTTON
                    && let Some(id) = window
                {
                    let raised = self.raise(id, Instant::now());
                    return Self::forward(if raised {
                        vec![Action::Focus(Some(id)), Self::redraw()]
                    } else {
                        vec![Action::Focus(Some(id))]
                    });
                }
                WmResponse::default()
            }
            Event::PointerAxis {
                vertical,
                horizontal,
                grabbed,
                ..
            } => {
                if grabbed || self.super_keys == 0 {
                    return WmResponse::default();
                }
                if vertical != 0.0 {
                    let new_scale = (self.camera.scale * (vertical * 0.01).exp()).clamp(0.05, 20.0);
                    zoom_camera(&mut self.camera, self.pointer, new_scale);
                }
                if horizontal != 0.0 {
                    let scale = self.camera.scale;
                    pan_camera(&mut self.camera, [-horizontal / scale, 0.0]);
                }
                Self::consume(vec![Self::redraw()])
            }
            _ => WmResponse::default(),
        }
    }

    fn layout(&self, desktop: &DesktopView<'_>, now: Instant) -> Layout {
        let mut next_frame = false;
        let items = self
            .windows
            .iter()
            .filter_map(|state| {
                let view = desktop.window(state.id)?;
                if !view.mapped || state.minimized {
                    return None;
                }
                let size = view.size?;
                let progress = state.animation.map_or(1.0, |start| {
                    let elapsed = now.saturating_duration_since(start);
                    if elapsed < ANIMATION_TIME {
                        next_frame = true;
                    }
                    (elapsed.as_secs_f64() / ANIMATION_TIME.as_secs_f64()).clamp(0.0, 1.0)
                });
                let scale = if state.maximized || state.fullscreen {
                    (f64::from(desktop.output_size[0]) / f64::from(size[0]))
                        .min(f64::from(desktop.output_size[1]) / f64::from(size[1]))
                        / self.camera.scale
                } else {
                    window_scale(desktop.output_size, size)
                } * (0.84 + 0.16 * progress);
                let mut origin = state.origin;
                if state.maximized || state.fullscreen {
                    origin = self.camera.origin;
                }
                Some(LayoutItem::Window(WindowPlacement {
                    window: state.id,
                    origin,
                    scale,
                    effect: Effect {
                        shader: ShaderId::custom(0),
                        parameters: [progress as f32, 0.0, 0.0, 0.0],
                        ..Effect::default()
                    },
                }))
            })
            .collect();
        Layout {
            camera: self.camera,
            items,
            next_frame,
        }
    }
}

fn move_origin(origin: [i64; 2], start: [f64; 2], current: [f64; 2], scale: f64) -> [i64; 2] {
    [0, 1].map(|axis| {
        let delta = ((current[axis] - start[axis]) / scale).round();
        if !delta.is_finite() {
            origin[axis]
        } else {
            origin[axis].saturating_add(delta.clamp(i64::MIN as f64, i64::MAX as f64) as i64)
        }
    })
}

fn resize_axis(size: u32, delta: f64, scale: f64, edge: i8) -> u32 {
    if edge == 0 {
        return size;
    }
    (f64::from(size) + delta * f64::from(edge) / scale)
        .round()
        .clamp(1.0, f64::from(u32::MAX)) as u32
}

fn window_scale(output: [u32; 2], size: [u32; 2]) -> f64 {
    (f64::from(output[0]) / f64::from(size[0]))
        .min(f64::from(output[1]) / f64::from(size[1]))
        .min(1.0)
}

fn centered_origin(camera: Camera, output: [u32; 2], size: [u32; 2], cascade: f64) -> [i64; 2] {
    let fit = window_scale(output, size);
    [0, 1].map(|axis| {
        let world_offset = camera.fractional_offset[axis]
            + (f64::from(output[axis]) / camera.scale - f64::from(size[axis]) * fit) * 0.5
            + cascade / camera.scale;
        camera.origin[axis]
            .saturating_add(world_offset.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64)
    })
}

// Camera fractional_offset remains in [0, 1), so slow pans retain precision.
fn pan_camera(camera: &mut Camera, delta: [f64; 2]) {
    for axis in 0..2 {
        let value = camera.fractional_offset[axis] + delta[axis];
        if !value.is_finite() {
            continue;
        }
        let whole = value.floor();
        let whole = whole.clamp(i64::MIN as f64, i64::MAX as f64) as i64;
        if let Some(origin) = camera.origin[axis].checked_add(whole) {
            camera.origin[axis] = origin;
            camera.fractional_offset[axis] = value - whole as f64;
        } else {
            camera.fractional_offset[axis] = if whole.is_negative() {
                0.0
            } else {
                1.0 - f64::EPSILON
            };
        }
    }
}

fn zoom_camera(camera: &mut Camera, cursor: [f64; 2], new_scale: f64) {
    let old_scale = camera.scale;
    let camera_delta = [
        cursor[0] * (1.0 / old_scale - 1.0 / new_scale),
        cursor[1] * (1.0 / old_scale - 1.0 / new_scale),
    ];
    pan_camera(camera, camera_delta);
    camera.scale = new_scale;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_keeps_fractional_pan_and_zoom_anchor() {
        let mut camera = Camera {
            origin: [1_000_000_000, -1_000_000_000],
            fractional_offset: [0.25, 0.75],
            scale: 1.0,
        };
        for _ in 0..10_000 {
            pan_camera(&mut camera, [0.0001, -0.0001]);
        }
        assert_eq!(camera.origin, [1_000_000_001, -1_000_000_001]);
        assert!((camera.fractional_offset[0] - 0.25).abs() < 1e-8);
        assert!((camera.fractional_offset[1] - 0.75).abs() < 1e-8);

        let cursor = [417.25, 233.5];
        let before = [
            camera.origin[0] as f64 + camera.fractional_offset[0] + cursor[0] / camera.scale,
            camera.origin[1] as f64 + camera.fractional_offset[1] + cursor[1] / camera.scale,
        ];
        zoom_camera(&mut camera, cursor, 2.75);
        let after = [
            camera.origin[0] as f64 + camera.fractional_offset[0] + cursor[0] / camera.scale,
            camera.origin[1] as f64 + camera.fractional_offset[1] + cursor[1] / camera.scale,
        ];
        assert!((before[0] - after[0]).abs() < 1e-6);
        assert!((before[1] - after[1]).abs() < 1e-6);
    }

    #[test]
    fn drag_position_is_based_on_start_not_previous_motion() {
        let initial = [120, 80];
        let pointer = [5.0, 8.0];
        let mut position = initial;
        for step in 0..=1_000 {
            let current = [pointer[0] + step as f64 * 0.01, pointer[1]];
            position = move_origin(initial, pointer, current, 2.0);
        }
        assert_eq!(position, [125, 80]);
    }

    #[test]
    fn initial_placement_centers_in_camera_space() {
        let camera = Camera {
            origin: [4_000, -8_000],
            fractional_offset: [0.3, 0.7],
            scale: 2.5,
        };
        let viewport = [1_200, 800];
        let size = [600, 400];
        let origin = centered_origin(camera, viewport, size, 0.0);
        for axis in 0..2 {
            let screen_origin =
                (origin[axis] - camera.origin[axis]) as f64 - camera.fractional_offset[axis];
            let screen_size = f64::from(size[axis]) * camera.scale;
            let expected = (f64::from(viewport[axis]) - screen_size) * 0.5;
            assert!((screen_origin * camera.scale - expected).abs() < camera.scale);
        }
    }
}
