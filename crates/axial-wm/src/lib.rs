use std::{collections::HashMap, time::Instant};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Effect, Event, InputDisposition, Layout,
    LayoutItem, PULSE_SHADER, ShaderId, ShaderSource, WindowId, WindowManager, WindowPlacement,
    WmResponse,
};

const SHADERS: [ShaderSource; 1] = [PULSE_SHADER];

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
}

pub struct AxialWm {
    positions: HashMap<WindowId, [i64; 2]>,
    states: HashMap<WindowId, [bool; 2]>,
    pointer: [f64; 2],
    super_keys: u8,
    drag: Option<Drag>,
    animations: HashMap<WindowId, Instant>,
}

impl AxialWm {
    pub fn new() -> Self {
        Self {
            positions: HashMap::new(),
            states: HashMap::new(),
            pointer: [0.0; 2],
            super_keys: 0,
            drag: None,
            animations: HashMap::new(),
        }
    }
}

impl WindowManager for AxialWm {
    fn shaders(&self) -> &[ShaderSource] {
        &SHADERS
    }

    fn update(&mut self, desktop: &DesktopView, event: Event) -> WmResponse {
        let (actions, input) = match event {
            Event::WindowCreated(window) => {
                let offset =
                    (window.get().saturating_sub(1).min(i64::MAX as u64) as i64).saturating_mul(24);
                self.positions.insert(window, [offset, offset]);
                (
                    vec![
                        Action::Configure(
                            window,
                            ConfigureRequest {
                                size: Some(desktop.output_size),
                                maximized: None,
                                fullscreen: None,
                            },
                        ),
                        Action::Focus(Some(window)),
                        Action::Redraw,
                    ],
                    InputDisposition::Forward,
                )
            }
            Event::WindowDestroyed(window) => {
                self.positions.remove(&window);
                self.states.remove(&window);
                self.animations.remove(&window);
                if self.drag.is_some_and(|drag| drag.window() == window) {
                    self.drag = None;
                }
                (vec![Action::Redraw], InputDisposition::Forward)
            }
            Event::WindowStateRequested {
                window,
                maximized,
                fullscreen,
            } => {
                let state = self.states.entry(window).or_default();
                if let Some(maximized) = maximized {
                    state[0] = maximized;
                }
                if let Some(fullscreen) = fullscreen {
                    state[1] = fullscreen;
                }
                (
                    vec![
                        Action::Configure(
                            window,
                            ConfigureRequest {
                                size: (state[0] || state[1]).then_some(desktop.output_size),
                                maximized,
                                fullscreen,
                            },
                        ),
                        Action::Redraw,
                    ],
                    InputDisposition::Consume,
                )
            }
            Event::WindowMapped(window) => {
                self.animations.insert(window, Instant::now());
                (vec![Action::Redraw], InputDisposition::Forward)
            }
            Event::WindowMinimizeRequested(_) => (Vec::new(), InputDisposition::Forward),
            Event::WindowUnmapped(window) => {
                self.animations.remove(&window);
                (vec![Action::Redraw], InputDisposition::Forward)
            }
            Event::WindowMoveRequest {
                window,
                button,
                pointer,
            } => {
                if let Some((size, origin)) = desktop
                    .window(window)
                    .and_then(|view| view.size)
                    .zip(self.positions.get(&window).copied())
                {
                    self.drag = Some(Drag::Move {
                        window,
                        button,
                        pointer,
                        origin,
                        scale: window_scale(desktop.output_size, size),
                        grabbed: true,
                    });
                    (vec![Action::Focus(Some(window))], InputDisposition::Consume)
                } else {
                    (Vec::new(), InputDisposition::Forward)
                }
            }
            Event::WindowResizeRequest {
                window,
                button,
                pointer,
                edges,
            } => {
                if let Some((size, origin)) = desktop
                    .window(window)
                    .and_then(|view| view.size)
                    .zip(self.positions.get(&window).copied())
                {
                    self.drag = Some(Drag::Resize {
                        window,
                        button,
                        pointer,
                        size,
                        origin,
                        scale: window_scale(desktop.output_size, size),
                        edges,
                        grabbed: true,
                    });
                    (vec![Action::Focus(Some(window))], InputDisposition::Consume)
                } else {
                    (Vec::new(), InputDisposition::Forward)
                }
            }
            // Smithay uses XKB keycodes, which are evdev keycodes plus 8.
            Event::KeyboardKey { key, pressed } if key == 133 || key == 134 => {
                let bit = if key == 133 { 1 } else { 2 };
                if pressed {
                    self.super_keys |= bit;
                } else {
                    self.super_keys &= !bit;
                }
                (Vec::new(), InputDisposition::Consume)
            }
            Event::PointerMotion {
                position, grabbed, ..
            } => {
                self.pointer = position;
                if self.drag.is_some_and(|drag| drag.grabbed() != grabbed) {
                    let actions = self
                        .drag
                        .take()
                        .map_or_else(Vec::new, |_| vec![Action::Redraw]);
                    (actions, InputDisposition::Forward)
                } else {
                    match self.drag {
                        Some(Drag::Move {
                            window,
                            button,
                            pointer,
                            origin,
                            scale,
                            grabbed: client_grab,
                        }) => {
                            let delta = [
                                ((position[0] - pointer[0]) / scale).round() as i64,
                                ((position[1] - pointer[1]) / scale).round() as i64,
                            ];
                            let moved = [
                                origin[0].saturating_add(delta[0]),
                                origin[1].saturating_add(delta[1]),
                            ];
                            self.positions.insert(window, moved);
                            self.drag = Some(Drag::Move {
                                window,
                                button,
                                pointer: position,
                                origin: moved,
                                scale,
                                grabbed: client_grab,
                            });
                            (vec![Action::Redraw], InputDisposition::Consume)
                        }
                        Some(Drag::Resize {
                            window,
                            button,
                            pointer,
                            size,
                            origin,
                            scale,
                            edges,
                            grabbed: client_grab,
                        }) => {
                            let delta = [position[0] - pointer[0], position[1] - pointer[1]];
                            let size = [
                                resize_axis(size[0], delta[0], scale, edges[0]),
                                resize_axis(size[1], delta[1], scale, edges[1]),
                            ];
                            let origin = [
                                origin[0].saturating_add(if edges[0] < 0 {
                                    delta[0].round() as i64
                                } else {
                                    0
                                }),
                                origin[1].saturating_add(if edges[1] < 0 {
                                    delta[1].round() as i64
                                } else {
                                    0
                                }),
                            ];
                            self.positions.insert(window, origin);
                            self.drag = Some(Drag::Resize {
                                window,
                                button,
                                pointer: position,
                                size,
                                origin,
                                scale,
                                edges,
                                grabbed: client_grab,
                            });
                            (
                                vec![
                                    Action::Configure(
                                        window,
                                        ConfigureRequest {
                                            size: Some(size),
                                            maximized: None,
                                            fullscreen: None,
                                        },
                                    ),
                                    Action::Redraw,
                                ],
                                InputDisposition::Consume,
                            )
                        }
                        None => (Vec::new(), InputDisposition::Forward),
                    }
                }
            }
            Event::PointerButton {
                button,
                pressed,
                window,
                grabbed,
            } => {
                if !pressed {
                    if self.drag.is_some_and(|drag| drag.button() == button) {
                        self.drag = None;
                        (
                            Vec::new(),
                            if grabbed {
                                InputDisposition::Forward
                            } else {
                                InputDisposition::Consume
                            },
                        )
                    } else {
                        (Vec::new(), InputDisposition::Forward)
                    }
                } else if !grabbed && pressed && self.super_keys != 0 {
                    if let Some(window) = window {
                        let drag = match button {
                            0x110 => desktop.window(window).and_then(|view| {
                                let size = view.size?;
                                Some(Drag::Move {
                                    window,
                                    button,
                                    pointer: self.pointer,
                                    origin: *self.positions.get(&window)?,
                                    scale: window_scale(desktop.output_size, size),
                                    grabbed: false,
                                })
                            }),
                            0x111 => desktop.window(window).and_then(|view| {
                                view.size
                                    .zip(self.positions.get(&window))
                                    .map(|(size, origin)| Drag::Resize {
                                        window,
                                        button,
                                        pointer: self.pointer,
                                        size,
                                        origin: *origin,
                                        scale: window_scale(desktop.output_size, size),
                                        edges: [1, 1],
                                        grabbed: false,
                                    })
                            }),
                            _ => None,
                        };
                        if let Some(drag) = drag {
                            self.drag = Some(drag);
                            (vec![Action::Focus(Some(window))], InputDisposition::Consume)
                        } else {
                            (Vec::new(), InputDisposition::Forward)
                        }
                    } else {
                        (Vec::new(), InputDisposition::Forward)
                    }
                } else if !grabbed && pressed && button == 0x110 {
                    (
                        window.map_or_else(Vec::new, |window| vec![Action::Focus(Some(window))]),
                        InputDisposition::Forward,
                    )
                } else {
                    (Vec::new(), InputDisposition::Forward)
                }
            }
            _ => (Vec::new(), InputDisposition::Forward),
        };
        WmResponse { actions, input }
    }

    fn layout(&self, desktop: &DesktopView, now: Instant) -> Layout {
        let mut next_frame = false;
        let items = desktop
            .windows()
            .iter()
            .filter_map(|window| {
                if !window.mapped {
                    return None;
                }
                let size = window.size?;
                let progress = self.animations.get(&window.id).map_or(1.0, |start| {
                    let progress = now.saturating_duration_since(*start).as_secs_f64() / 0.18;
                    if progress < 1.0 {
                        next_frame = true;
                    }
                    0.8 + 0.2 * progress.clamp(0.0, 1.0)
                });
                Some(LayoutItem::Window(WindowPlacement {
                    window: window.id,
                    origin: if self
                        .states
                        .get(&window.id)
                        .is_some_and(|state| state[0] || state[1])
                    {
                        [0, 0]
                    } else {
                        self.positions[&window.id]
                    },
                    scale: window_scale(desktop.output_size, size) * progress,
                    effect: Effect {
                        shader: ShaderId::custom(0),
                        parameters: [progress as f32, 0.0, 0.0, 0.0],
                    },
                }))
            })
            .collect();
        Layout {
            camera: Camera {
                origin: [0, 0],
                fractional_offset: [0.0, 0.0],
                scale: 1.0,
            },
            items,
            next_frame,
        }
    }
}

impl Drag {
    fn window(self) -> WindowId {
        match self {
            Self::Move { window, .. } | Self::Resize { window, .. } => window,
        }
    }

    fn button(self) -> u32 {
        match self {
            Self::Move { button, .. } | Self::Resize { button, .. } => button,
        }
    }

    fn grabbed(self) -> bool {
        match self {
            Self::Move { grabbed, .. } | Self::Resize { grabbed, .. } => grabbed,
        }
    }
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
    (output[0] as f64 / size[0] as f64)
        .min(output[1] as f64 / size[1] as f64)
        .min(1.0)
}
