//! Two-dimensional workspace and Home-modified input operations.

use std::time::{Duration, Instant};

use smithay::{
    backend::input::KeyState,
    input::keyboard::{Keysym, ModifiersState, keysyms},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::shell::xdg::ToplevelSurface,
};

use crate::state::ShmImage;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub struct Window {
    pub id: u64,
    pub surface: ToplevelSurface,
    pub rect: Rect,
    pub image: Option<ShmImage>,
    pub size_initialized: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum KeyAction {
    Forward,
    Consumed,
    SwitchVt(i32),
    Quit,
}

pub struct WindowManager {
    pub windows: Vec<Window>,
    pub focused: Option<usize>,
    pub pointer: (f64, f64),
    pub viewport: (f32, f32),
    pub zoom: f32,
    pub home: bool,
    pub debug_output: bool,
    home_since: Option<Instant>,
    debug_key_down: bool,
    pub modifiers: ModifiersState,
    pub grid: (i32, i32),
    pub output: (i32, i32),
    next_window_id: u64,
    view_changed: bool,
    window_changed: bool,
    window_resized: bool,
    resize_direction: (f32, f32),
    resize_anchor: (f32, f32),
}

impl WindowManager {
    pub fn new(grid: (i32, i32), output: (i32, i32)) -> Self {
        Self {
            windows: Vec::new(),
            focused: None,
            pointer: (0.0, 0.0),
            viewport: (0.0, 0.0),
            zoom: 1.0,
            home: false,
            debug_output: false,
            home_since: None,
            debug_key_down: false,
            modifiers: ModifiersState::default(),
            grid,
            output,
            next_window_id: 1,
            view_changed: false,
            window_changed: false,
            window_resized: false,
            resize_direction: (0.0, 0.0),
            resize_anchor: (0.0, 0.0),
        }
    }

    pub fn add(&mut self, surface: ToplevelSurface) -> usize {
        let rect = self.first_free();
        let id = self.next_window_id;
        self.next_window_id += 1;
        self.windows.push(Window {
            id,
            surface,
            rect,
            image: None,
            size_initialized: false,
        });
        let index = self.windows.len() - 1;
        self.focused = Some(index);
        self.viewport = (rect.x, rect.y);
        index
    }

    pub fn remove(&mut self, surface: &WlSurface) {
        let focused = self.focused.and_then(|index| {
            self.windows
                .get(index)
                .map(|window| window.surface.wl_surface().clone())
        });
        self.windows
            .retain(|window| window.surface.wl_surface() != surface);
        self.focused = focused
            .as_ref()
            .and_then(|surface| self.window(surface))
            .or_else(|| (!self.windows.is_empty()).then_some(0));
    }

    pub fn focus(&mut self, index: usize) {
        if index + 1 < self.windows.len() {
            let window = self.windows.remove(index);
            self.windows.push(window);
        }
        self.focused = Some(self.windows.len() - 1);
    }

    pub fn window(&self, surface: &WlSurface) -> Option<usize> {
        self.windows
            .iter()
            .position(|window| window.surface.wl_surface() == surface)
    }

    pub fn key(&mut self, sym: Keysym, state: KeyState, modifiers: ModifiersState) -> KeyAction {
        self.modifiers = modifiers;
        let sym = sym.raw();
        if modifiers.ctrl && modifiers.alt {
            if let Some(vt) = vt_for_key(sym) {
                return if state == KeyState::Pressed {
                    KeyAction::SwitchVt(vt)
                } else {
                    KeyAction::Consumed
                };
            }
            if sym == keysyms::KEY_Escape {
                return if state == KeyState::Pressed {
                    KeyAction::Quit
                } else {
                    KeyAction::Consumed
                };
            }
        }
        if sym == keysyms::KEY_F12 {
            match state {
                KeyState::Pressed if !self.debug_key_down => {
                    self.debug_output = !self.debug_output;
                    self.debug_key_down = true;
                }
                KeyState::Pressed => {}
                KeyState::Released => self.debug_key_down = false,
            }
            return KeyAction::Consumed;
        }
        if sym == keysyms::KEY_Home {
            if state == KeyState::Pressed && !self.home {
                self.home = true;
                self.home_since = Some(Instant::now());
                self.view_changed = false;
                self.window_changed = false;
                self.window_resized = false;
                self.resize_direction = (0.0, 0.0);
            } else if state == KeyState::Released {
                self.finish();
            }
            return KeyAction::Consumed;
        }
        if self.home && state == KeyState::Pressed {
            let direction = match sym {
                keysyms::KEY_Left => (-1.0, 0.0),
                keysyms::KEY_Right => (1.0, 0.0),
                keysyms::KEY_Up => (0.0, -1.0),
                keysyms::KEY_Down => (0.0, 1.0),
                _ => return KeyAction::Forward,
            };
            if modifiers.ctrl && modifiers.alt {
                return KeyAction::Consumed;
            }
            if modifiers.alt {
                self.resize_step(direction.0, direction.1);
            } else {
                let delta = (
                    direction.0 * self.grid.0 as f32,
                    direction.1 * self.grid.1 as f32,
                );
                self.viewport.0 += delta.0;
                self.viewport.1 += delta.1;
                self.view_changed = true;
                if modifiers.ctrl {
                    self.move_window(delta.0, delta.1);
                }
            }
            return KeyAction::Consumed;
        }
        if self.home
            && matches!(
                sym,
                keysyms::KEY_Left | keysyms::KEY_Right | keysyms::KEY_Up | keysyms::KEY_Down
            )
        {
            return KeyAction::Consumed;
        }
        KeyAction::Forward
    }

    pub fn motion(&mut self, dx: f64, dy: f64) -> bool {
        if !self.home {
            self.pointer.0 = (self.pointer.0 + dx).clamp(0.0, f64::from(self.output.0));
            self.pointer.1 = (self.pointer.1 + dy).clamp(0.0, f64::from(self.output.1));
            return false;
        }
        let scale = self.zoom * if self.overview() { 0.22 } else { 1.0 };
        let delta = (dx as f32 / scale, dy as f32 / scale);
        if self.modifiers.ctrl {
            self.viewport.0 += delta.0;
            self.viewport.1 += delta.1;
            self.view_changed = true;
            self.move_window(delta.0, delta.1);
        } else if !self.modifiers.alt {
            self.viewport.0 += delta.0;
            self.viewport.1 += delta.1;
            self.view_changed = true;
        }
        if self.modifiers.alt {
            self.resize(delta.0, delta.1);
        }
        true
    }

    pub fn scroll(&mut self, steps: f64) -> bool {
        if !self.home {
            return false;
        }
        let old = self.zoom;
        self.zoom = (self.zoom * 1.1_f32.powf(-steps as f32)).clamp(0.1, 1.0);
        let anchor = (
            self.viewport.0 + self.pointer.0 as f32 / old,
            self.viewport.1 + self.pointer.1 as f32 / old,
        );
        self.viewport = (
            anchor.0 - self.pointer.0 as f32 / self.zoom,
            anchor.1 - self.pointer.1 as f32 / self.zoom,
        );
        true
    }

    fn move_window(&mut self, dx: f32, dy: f32) {
        if let Some(window) = self.focused.and_then(|index| self.windows.get_mut(index)) {
            window.rect.x += dx;
            window.rect.y += dy;
            self.window_changed = true;
            if self.resize_direction != (0.0, 0.0) {
                self.resize_anchor.0 += dx;
                self.resize_anchor.1 += dy;
            }
        }
    }

    fn resize(&mut self, dx: f32, dy: f32) {
        let Some(window) = self.focused.and_then(|index| self.windows.get_mut(index)) else {
            return;
        };
        let rect = &mut window.rect;
        if self.resize_direction.0 == 0.0 && dx != 0.0 {
            self.resize_direction.0 = dx.signum();
            self.resize_anchor.0 = if dx > 0.0 { rect.x } else { rect.x + rect.w };
        }
        if self.resize_direction.1 == 0.0 && dy != 0.0 {
            self.resize_direction.1 = dy.signum();
            self.resize_anchor.1 = if dy > 0.0 { rect.y } else { rect.y + rect.h };
        }
        if self.resize_direction.0 != 0.0 {
            rect.w = (rect.w + self.resize_direction.0 * dx).max(self.grid.0 as f32);
            rect.x = if self.resize_direction.0 < 0.0 {
                self.resize_anchor.0 - rect.w
            } else {
                self.resize_anchor.0
            };
        }
        if self.resize_direction.1 != 0.0 {
            rect.h = (rect.h + self.resize_direction.1 * dy).max(self.grid.1 as f32);
            rect.y = if self.resize_direction.1 < 0.0 {
                self.resize_anchor.1 - rect.h
            } else {
                self.resize_anchor.1
            };
        }
        self.window_changed = true;
        self.window_resized = true;
    }

    fn resize_step(&mut self, dx: f32, dy: f32) {
        let Some(window) = self.focused.and_then(|index| self.windows.get_mut(index)) else {
            return;
        };
        window.rect.w = (window.rect.w + dx * self.grid.0 as f32).max(self.grid.0 as f32);
        window.rect.h = (window.rect.h + dy * self.grid.1 as f32).max(self.grid.1 as f32);
        self.window_changed = true;
        self.window_resized = true;
    }

    fn finish(&mut self) {
        self.home = false;
        self.home_since = None;
        if self.view_changed {
            self.viewport.0 = snap(self.viewport.0, self.grid.0 as f32);
            self.viewport.1 = snap(self.viewport.1, self.grid.1 as f32);
        }
        if self.window_changed {
            if let Some(window) = self.focused.and_then(|index| self.windows.get_mut(index)) {
                window.rect.x = snap(window.rect.x, self.grid.0 as f32);
                window.rect.y = snap(window.rect.y, self.grid.1 as f32);
                if self.window_resized {
                    window.rect.w = snap(window.rect.w, self.grid.0 as f32).max(self.grid.0 as f32);
                    window.rect.h = snap(window.rect.h, self.grid.1 as f32).max(self.grid.1 as f32);
                }
            }
        }
        self.view_changed = false;
        self.window_changed = false;
        self.window_resized = false;
    }

    pub fn overview(&self) -> bool {
        self.home_since
            .is_some_and(|since| since.elapsed() >= Duration::from_millis(200))
    }

    fn first_free(&self) -> Rect {
        let x = snap(self.viewport.0, self.grid.0 as f32);
        let y = snap(self.viewport.1, self.grid.1 as f32);
        let mut cell = 0;
        loop {
            let rect = Rect {
                x: x + (cell % 4 * self.grid.0) as f32,
                y: y + (cell / 4 * self.grid.1) as f32,
                w: self.grid.0 as f32,
                h: self.grid.1 as f32,
            };
            if self
                .windows
                .iter()
                .all(|window| !overlaps(rect, window.rect))
            {
                return rect;
            }
            cell += 1;
        }
    }

    pub fn hit_test(&self) -> Option<usize> {
        let point = (
            self.viewport.0 + self.pointer.0 as f32 / self.zoom,
            self.viewport.1 + self.pointer.1 as f32 / self.zoom,
        );
        self.windows.iter().rposition(|window| {
            point.0 >= window.rect.x
                && point.0 < window.rect.x + window.rect.w
                && point.1 >= window.rect.y
                && point.1 < window.rect.y + window.rect.h
        })
    }

    pub fn pointer_origin(&self, index: usize) -> (f64, f64) {
        let rect = self.windows[index].rect;
        (rect.x as f64, rect.y as f64)
    }

    pub fn world_pointer(&self) -> (f64, f64) {
        (
            f64::from(self.viewport.0) + self.pointer.0 / f64::from(self.zoom),
            f64::from(self.viewport.1) + self.pointer.1 / f64::from(self.zoom),
        )
    }
}

fn snap(value: f32, grid: f32) -> f32 {
    (value / grid).round() * grid
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
}

fn vt_for_key(sym: u32) -> Option<i32> {
    Some(match sym {
        keysyms::KEY_F1 => 1,
        keysyms::KEY_F2 => 2,
        keysyms::KEY_F3 => 3,
        keysyms::KEY_F4 => 4,
        keysyms::KEY_F5 => 5,
        keysyms::KEY_F6 => 6,
        keysyms::KEY_F7 => 7,
        keysyms::KEY_F8 => 8,
        keysyms::KEY_F9 => 9,
        keysyms::KEY_F10 => 10,
        keysyms::KEY_F11 => 11,
        keysyms::KEY_F12 => 12,
        _ => return None,
    })
}
