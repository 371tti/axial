//! Wayland protocol state and client-provided SHM images.

use std::{
    collections::{HashMap, HashSet},
    ptr,
};

use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState},
    input::{
        Seat, SeatState,
        keyboard::{FilterResult, Keycode},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::{
        DisplayHandle,
        backend::{ClientData, ClientId, DisconnectReason},
        protocol::{wl_shm, wl_surface::WlSurface},
    },
    utils::{Physical, SERIAL_COUNTER, Size},
    wayland::{
        compositor::{
            BufferAssignment, CompositorClientState, CompositorState, SurfaceAttributes,
            with_states,
        },
        shell::xdg::{ToplevelSurface, XdgShellState},
        shm::{ShmState, with_buffer_contents},
    },
};

use crate::{
    output::{OutputInfo, bounds},
    wm::{KeyAction, WindowManager},
};

pub struct App {
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    pub seat_state: SeatState<Self>,
    pub seat: Seat<Self>,
    agent_inputs: HashMap<u64, AgentInput>,
    pub wm: WindowManager,
    pub outputs: Vec<Output>,
    pub dirty: bool,
}

struct AgentInput {
    seat: Seat<App>,
    focused: Option<u64>,
    pointer: (f64, f64),
    pressed_buttons: HashSet<u32>,
}

impl App {
    pub fn new(display: &DisplayHandle, infos: &[OutputInfo], grid: (i32, i32)) -> Self {
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(display, "axial");
        seat.add_keyboard(Default::default(), 200, 25)
            .expect("create keyboard");
        seat.add_pointer();
        let outputs = infos
            .iter()
            .map(|info| {
                let output = Output::new(
                    info.name.clone(),
                    PhysicalProperties {
                        size: (0, 0).into(),
                        subpixel: Subpixel::Unknown,
                        make: "Axial".into(),
                        model: "Direct display".into(),
                    },
                );
                let size: Size<i32, Physical> = info.size.into();
                let mode = Mode {
                    size,
                    refresh: info.refresh,
                };
                output.change_current_state(
                    Some(mode),
                    Some(info.transform),
                    Some(Scale::Integer(1)),
                    Some(info.position.into()),
                );
                output.set_preferred(mode);
                output.create_global::<Self>(display);
                output
            })
            .collect();
        let (_, _, width, height) = bounds(infos);
        Self {
            compositor_state: CompositorState::new::<Self>(display),
            xdg_shell_state: XdgShellState::new::<Self>(display),
            shm_state: ShmState::new::<Self>(display, vec![]),
            seat_state,
            seat,
            agent_inputs: HashMap::new(),
            wm: WindowManager::new(grid, (width, height)),
            outputs,
            dirty: true,
        }
    }

    pub fn set_output_modes(&mut self, infos: &[OutputInfo]) {
        self.dirty = true;
        let (_, _, width, height) = bounds(infos);
        self.wm.output = (width, height);
        for (output, info) in self.outputs.iter().zip(infos) {
            let size: Size<i32, Physical> = info.size.into();
            output.change_current_state(
                Some(Mode {
                    size,
                    refresh: info.refresh,
                }),
                Some(info.transform),
                Some(Scale::Integer(1)),
                Some(info.position.into()),
            );
        }
    }

    pub fn add_toplevel(&mut self, surface: ToplevelSurface) {
        self.dirty = true;
        let index = self.wm.add(surface);
        log::info!("new toplevel ({} window(s))", self.wm.windows.len());
        self.focus(index, 0);
    }

    pub fn remove_toplevel(&mut self, surface: &WlSurface) {
        self.dirty = true;
        if let Some(id) = self
            .wm
            .windows
            .iter()
            .find(|window| window.surface.wl_surface() == surface)
            .map(|window| window.id)
        {
            let agents = self
                .agent_inputs
                .iter()
                .filter_map(|(agent, input)| (input.focused == Some(id)).then_some(*agent))
                .collect::<Vec<_>>();
            for agent in agents {
                self.deactivate_agent_input(agent, 0);
            }
        }
        self.wm.remove(surface);
        log::info!(
            "toplevel removed ({} window(s) remain)",
            self.wm.windows.len()
        );
        if let Some(index) = self.wm.focused {
            self.focus(index, 0);
        } else {
            if let Some(keyboard) = self.seat.get_keyboard() {
                keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
            }
            if let Some(pointer) = self.seat.get_pointer() {
                pointer.motion(
                    self,
                    None,
                    &MotionEvent {
                        location: self.wm.world_pointer().into(),
                        serial: SERIAL_COUNTER.next_serial(),
                        time: 0,
                    },
                );
                pointer.frame(self);
            }
        }
    }

    pub fn configure(&self, index: usize, size: Option<(i32, i32)>) {
        let window = &self.wm.windows[index];
        let active = self.wm.focused == Some(index);
        window.surface.with_pending_state(|state| {
            if let Some((width, height)) = size {
                state.size = Some((width, height).into());
            }
            let activated = smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Activated;
            if active { state.states.set(activated); } else { state.states.unset(activated); }
        });
        window.surface.send_configure();
    }

    fn configure_if_resized(&self, before: Option<(WlSurface, i32, i32)>) {
        let Some((surface, width, height)) = before else {
            return;
        };
        if let Some(index) = self.wm.window(&surface) {
            let rect = self.wm.windows[index].rect;
            if (rect.w as i32, rect.h as i32) != (width, height) {
                self.configure(index, Some((rect.w as i32, rect.h as i32)));
            }
        }
    }

    fn focused_size(&self) -> Option<(WlSurface, i32, i32)> {
        let window = self
            .wm
            .focused
            .and_then(|index| self.wm.windows.get(index))?;
        Some((
            window.surface.wl_surface().clone(),
            window.rect.w as i32,
            window.rect.h as i32,
        ))
    }

    fn focus(&mut self, index: usize, time: u32) {
        self.dirty = true;
        self.wm.focus(index);
        let index = self.wm.windows.len() - 1;
        let surface = self.wm.windows[index].surface.wl_surface().clone();
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(surface.clone()), SERIAL_COUNTER.next_serial());
        }
        for i in 0..self.wm.windows.len() {
            self.configure(i, None);
        }
        let origin = self.wm.pointer_origin(index);
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.motion(
                self,
                Some((surface, origin.into())),
                &MotionEvent {
                    location: self.wm.world_pointer().into(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
    }

    pub fn key(&mut self, key: Keycode, state: KeyState, time: u32) -> KeyAction {
        self.dirty = true;
        let before = self.focused_size();
        let Some(keyboard) = self.seat.get_keyboard() else {
            return KeyAction::Forward;
        };
        let action = keyboard
            .input(
                self,
                key,
                state,
                SERIAL_COUNTER.next_serial(),
                time,
                |app, modifiers, sym| match app.wm.key(
                    sym.raw_syms()
                        .first()
                        .copied()
                        .unwrap_or(smithay::input::keyboard::keysyms::KEY_NoSymbol.into()),
                    state,
                    *modifiers,
                ) {
                    KeyAction::Forward => FilterResult::Forward,
                    action => FilterResult::Intercept(action),
                },
            )
            .unwrap_or(KeyAction::Forward);
        self.configure_if_resized(before);
        action
    }

    pub fn motion(&mut self, dx: f64, dy: f64, time: u32) {
        self.dirty = true;
        let before = self.focused_size();
        if self.wm.motion(dx, dy) {
            self.configure_if_resized(before);
            return;
        }
        let target = self.wm.hit_test();
        if let Some(index) = target {
            if self.wm.focused != Some(index) {
                self.focus(index, time);
                return;
            }
        }
        let focus = target.map(|index| {
            let window = &self.wm.windows[index];
            (
                window.surface.wl_surface().clone(),
                self.wm.pointer_origin(index).into(),
            )
        });
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.motion(
                self,
                focus,
                &MotionEvent {
                    location: self.wm.world_pointer().into(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
        self.configure_if_resized(before);
    }

    pub fn button(&mut self, button: u32, state: smithay::backend::input::ButtonState, time: u32) {
        if self.wm.home {
            return;
        }
        self.dirty = true;
        if let Some(index) = self.wm.hit_test() {
            if self.wm.focused != Some(index) {
                self.focus(index, time);
            }
        }
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.button(
                self,
                &ButtonEvent {
                    button,
                    state,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
    }

    pub fn axis(&mut self, frame: AxisFrame, vertical_steps: f64) {
        self.dirty = true;
        if self.wm.scroll(vertical_steps) {
            return;
        }
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.axis(self, frame);
        }
    }

    pub fn add_agent_input(&mut self, display: &DisplayHandle, id: u64) -> std::io::Result<()> {
        if self.agent_inputs.contains_key(&id) {
            return Ok(());
        }
        let mut seat = self
            .seat_state
            .new_wl_seat(display, format!("axial-agent-{id}"));
        seat.add_keyboard(Default::default(), 200, 25)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        seat.add_pointer();
        self.agent_inputs.insert(
            id,
            AgentInput {
                seat,
                focused: None,
                pointer: (0.0, 0.0),
                pressed_buttons: HashSet::new(),
            },
        );
        Ok(())
    }

    pub fn deactivate_agent_input(&mut self, id: u64, time: u32) {
        let Some(input) = self.agent_inputs.get_mut(&id) else {
            return;
        };
        let seat = input.seat.clone();
        input.focused = None;
        let buttons = std::mem::take(&mut input.pressed_buttons);
        if let Some(keyboard) = seat.get_keyboard() {
            for key in keyboard.pressed_keys() {
                let _ = keyboard.input(
                    self,
                    key,
                    KeyState::Released,
                    SERIAL_COUNTER.next_serial(),
                    time,
                    |_, _, _| -> FilterResult<()> { FilterResult::Forward },
                );
            }
            keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        }
        if let Some(pointer) = seat.get_pointer() {
            for button in buttons {
                pointer.button(
                    self,
                    &ButtonEvent {
                        button,
                        state: ButtonState::Released,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
            }
            pointer.frame(self);
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location: (0.0, 0.0).into(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
    }

    pub fn agent_focus(&mut self, id: u64, window_id: u64, time: u32) -> bool {
        let Some(index) = self
            .wm
            .windows
            .iter()
            .position(|window| window.id == window_id)
        else {
            return false;
        };
        let window = &self.wm.windows[index];
        let rect = window.rect;
        let surface = window.surface.wl_surface().clone();
        let Some(input) = self.agent_inputs.get_mut(&id) else {
            return false;
        };
        input.focused = Some(window_id);
        input.pointer = (f64::from(rect.w) / 2.0, f64::from(rect.h) / 2.0);
        let local = input.pointer;
        let seat = input.seat.clone();
        if let Some(keyboard) = seat.get_keyboard() {
            keyboard.set_focus(self, Some(surface.clone()), SERIAL_COUNTER.next_serial());
        }
        if let Some(pointer) = seat.get_pointer() {
            pointer.motion(
                self,
                Some((surface, (f64::from(rect.x), f64::from(rect.y)).into())),
                &MotionEvent {
                    location: (f64::from(rect.x) + local.0, f64::from(rect.y) + local.1).into(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
        true
    }

    pub fn agent_key(&mut self, id: u64, evdev_code: u32, state: KeyState, time: u32) -> bool {
        let Some(input) = self.agent_inputs.get(&id) else {
            return false;
        };
        if input.focused.is_none() {
            return false;
        }
        let Some(key) = evdev_code.checked_add(8).map(Keycode::new) else {
            return false;
        };
        let Some(keyboard) = input.seat.get_keyboard() else {
            return false;
        };
        let _ = keyboard.input(
            self,
            key,
            state,
            SERIAL_COUNTER.next_serial(),
            time,
            |_, _, _| -> FilterResult<()> { FilterResult::Forward },
        );
        true
    }

    pub fn agent_motion(&mut self, id: u64, dx: f64, dy: f64, time: u32) -> bool {
        let Some(input) = self.agent_inputs.get(&id) else {
            return false;
        };
        let Some(window_id) = input.focused else {
            return false;
        };
        let seat = input.seat.clone();
        let Some(window) = self.wm.windows.iter().find(|window| window.id == window_id) else {
            return false;
        };
        let surface = window.surface.wl_surface().clone();
        let rect = window.rect;
        let Some(input) = self.agent_inputs.get_mut(&id) else {
            return false;
        };
        input.pointer.0 = (input.pointer.0 + dx).clamp(0.0, f64::from(rect.w));
        input.pointer.1 = (input.pointer.1 + dy).clamp(0.0, f64::from(rect.h));
        let location = (
            f64::from(rect.x) + input.pointer.0,
            f64::from(rect.y) + input.pointer.1,
        );
        if let Some(pointer) = seat.get_pointer() {
            pointer.motion(
                self,
                Some((surface, (f64::from(rect.x), f64::from(rect.y)).into())),
                &MotionEvent {
                    location: location.into(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
        true
    }

    pub fn agent_button(&mut self, id: u64, button: u32, state: ButtonState, time: u32) -> bool {
        let Some(input) = self.agent_inputs.get(&id) else {
            return false;
        };
        if input.focused.is_none() {
            return false;
        }
        let Some(pointer) = input.seat.get_pointer() else {
            return false;
        };
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
        let Some(input) = self.agent_inputs.get_mut(&id) else {
            return false;
        };
        match state {
            ButtonState::Pressed => {
                input.pressed_buttons.insert(button);
            }
            ButtonState::Released => {
                input.pressed_buttons.remove(&button);
            }
        }
        true
    }

    pub fn agent_scroll(&mut self, id: u64, steps: f64, time: u32) -> bool {
        let Some(input) = self.agent_inputs.get(&id) else {
            return false;
        };
        if input.focused.is_none() {
            return false;
        }
        let Some(pointer) = input.seat.get_pointer() else {
            return false;
        };
        let frame = AxisFrame::new(time)
            .source(AxisSource::Wheel)
            .value(Axis::Vertical, steps * 40.0)
            .v120(Axis::Vertical, (steps * 120.0).round() as i32);
        pointer.axis(self, frame);
        pointer.frame(self);
        true
    }

    pub fn commit(&mut self, surface: &WlSurface) {
        let Some(index) = self.wm.window(surface) else {
            return;
        };
        self.dirty = true;
        let (assignment, scale) = with_states(surface, |data| {
            let mut cached = data.cached_state.get::<SurfaceAttributes>();
            let attributes = cached.current();
            (attributes.buffer.take(), attributes.buffer_scale)
        });
        match assignment {
            Some(BufferAssignment::Removed) => {
                self.dirty = true;
                self.wm.windows[index].image = None;
            }
            Some(BufferAssignment::NewBuffer(buffer)) => {
                let image = with_buffer_contents(&buffer, |ptr, length, data| {
                    let bytes = usize::try_from(data.stride.checked_mul(data.height)?).ok()?;
                    let offset = usize::try_from(data.offset).ok()?;
                    if offset.checked_add(bytes)? > length {
                        return None;
                    }
                    let mut pixels = vec![0; bytes];
                    unsafe {
                        ptr::copy_nonoverlapping(ptr.add(offset), pixels.as_mut_ptr(), bytes);
                    }
                    Some(ShmImage {
                        width: data.width as u32,
                        height: data.height as u32,
                        stride: data.stride as u32,
                        opaque: data.format == wl_shm::Format::Xrgb8888,
                        pixels,
                    })
                })
                .ok()
                .flatten();
                if let Some(image) = image {
                    self.dirty = true;
                    if !self.wm.windows[index].size_initialized {
                        self.wm.windows[index].rect.w = image.width as f32 / scale as f32;
                        self.wm.windows[index].rect.h = image.height as f32 / scale as f32;
                        self.wm.windows[index].size_initialized = true;
                    }
                    self.wm.windows[index].image = Some(image);
                }
                buffer.release();
            }
            None => {}
        }
    }
}

pub struct ShmImage {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub opaque: bool,
    pub pixels: Vec<u8>,
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}
