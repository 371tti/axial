use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        input::{
            AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event as _, InputEvent, KeyState,
            KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
        },
        libinput::LibinputInputBackend,
    },
    input::{
        keyboard::Keycode,
        pointer::{AxisFrame, RelativeMotionEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

use crate::{Event, InputDisposition, Layout, Result, WindowManager, draw::Hit, runtime::Runtime};

pub(super) struct Input {
    keys: HashMap<u32, bool>,
    prefix: Option<(Keycode, u32, Option<WlSurface>)>,
    buttons: HashMap<u32, bool>,
    last_hit: Option<Hit>,
    time: u32,
    repeat: Option<KeyRepeat>,
    repeat_delay: Duration,
    repeat_interval: Option<Duration>,
}

#[derive(Clone, Copy)]
struct KeyRepeat {
    key: Keycode,
    next: Instant,
}

impl Input {
    pub(super) fn new(repeat_delay_ms: i32, repeat_rate: i32) -> Self {
        let repeat_interval = (repeat_rate > 0)
            .then(|| Duration::from_nanos((1_000_000_000 / repeat_rate as u64).max(1)));
        Self {
            keys: HashMap::new(),
            prefix: None,
            buttons: HashMap::new(),
            last_hit: None,
            time: 0,
            repeat: None,
            repeat_delay: Duration::from_millis(repeat_delay_ms as u64),
            repeat_interval,
        }
    }

    pub(super) fn repeat_at(&self) -> Option<Instant> {
        self.repeat.map(|repeat| repeat.next)
    }

    pub(super) fn repeat_due(&self, now: Instant) -> Option<Keycode> {
        self.repeat
            .filter(|repeat| repeat.next <= now)
            .map(|repeat| repeat.key)
    }

    fn start_repeat(&mut self, key: Keycode) {
        self.repeat = self.repeat_interval.map(|_| KeyRepeat {
            key,
            next: Instant::now() + self.repeat_delay,
        });
    }

    fn advance_repeat(&mut self, key: Keycode, now: Instant) {
        self.repeat = self.repeat_interval.map(|interval| KeyRepeat {
            key,
            next: now + interval,
        });
    }

    fn cancel_repeat(&mut self, key: Keycode) {
        if self.repeat.is_some_and(|repeat| repeat.key == key) {
            self.repeat = None;
        }
    }
}

// A change of modifiers, focus policy or grab between press and release must
// never leave an unmatched release or a stuck button in a client.
fn forward(pressed: &mut HashMap<u32, bool>, code: u32, down: bool, decision: bool) -> bool {
    if down {
        *pressed.entry(code).or_insert(decision)
    } else {
        pressed.remove(&code).unwrap_or(false)
    }
}

impl<W: WindowManager> Runtime<W> {
    pub fn input_event(&mut self, event: InputEvent<LibinputInputBackend>) -> Result<()> {
        match event {
            InputEvent::Keyboard { event } => {
                // Multiple devices share a seat. Report only the first press and last release.
                let state = event.state();
                if event.count() == u32::from(state == KeyState::Pressed) {
                    self.key(event.key_code(), state, event.time_msec())?;
                }
            }
            InputEvent::PointerMotion { event } => {
                let delta = event.delta();
                let [x, y] = self.desktop.pointer;
                self.motion(
                    [x + delta.x, y + delta.y],
                    Some(RelativeMotionEvent {
                        delta,
                        delta_unaccel: event.delta_unaccel(),
                        utime: event.time(),
                    }),
                    event.time_msec(),
                )?;
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let [w, h] = self.desktop.views[&self.desktop.active].size;
                let pos = event.position_transformed((w as i32, h as i32).into());
                self.motion([pos.x, pos.y], None, event.time_msec())?;
            }
            InputEvent::PointerButton { event } => {
                let pressed = event.state() == ButtonState::Pressed;
                if event.seat_button_count() == u32::from(pressed) {
                    self.button(event.button_code(), pressed, event.time_msec())?;
                }
            }
            InputEvent::PointerAxis { event } => {
                let (amount, frame) = axis_frame(&event)?;
                self.axis(amount, frame, event.time_msec())?;
            }
            _ => {}
        }
        self.drain_wayland()
    }

    pub(super) fn axis(&mut self, amount: [f64; 2], frame: AxisFrame, time: u32) -> Result<()> {
        let grabbed = self.control.pointer_is_grabbed();
        let disposition = self.update(Event::PointerAxis {
            horizontal: amount[0],
            vertical: amount[1],
            grabbed: grabbed || (self.control.selected_seat() == 0 && self.management.active()),
        })?;
        if grabbed || disposition == InputDisposition::Forward {
            let target = self.hit()?;
            if grabbed || target.is_some() {
                self.point(target, time);
                self.control.pointer_axis(frame);
            }
        }
        Ok(())
    }

    pub(super) fn key(&mut self, key: Keycode, state: KeyState, time: u32) -> Result<()> {
        let index = self.control.selected_seat();
        let code = key.raw();
        let pressed = state == KeyState::Pressed;
        let held = |key| self.inputs[index].keys.contains_key(&key);
        // XKB keycodes are evdev + 8. Keep the exit chord available during grabs.
        if index == 0 && pressed && code == 9 && (held(37) || held(105)) && (held(64) || held(108))
        {
            self.stop = true;
            return Ok(());
        }
        let grabbed = self.control.keyboard_is_grabbed()
            || (self.control.selected_seat() == 0 && self.management.active());
        let disposition = self.update(Event::KeyboardKey {
            repeat: false,
            key: code,
            pressed,
            grabbed,
        })?;
        if pressed && disposition == InputDisposition::Repeat {
            self.inputs[index].start_repeat(key);
        } else if !pressed {
            self.inputs[index].cancel_repeat(key);
        }
        // Ordinary keys such as Home can start a shortcut, but a tap should
        // still reach the original client. Don't replay it into a new focus.
        if self.inputs[index]
            .prefix
            .as_ref()
            .is_some_and(|(k, _, _)| pressed || *k == key)
            && let Some((prefix, at, focus)) = self.inputs[index].prefix.take()
        {
            let send = disposition != InputDisposition::ConsumeChord
                && !grabbed
                && focus == self.control.keyboard_focus();
            self.inputs[index].keys.insert(prefix.raw(), send);
            self.control
                .keyboard_input(prefix, KeyState::Pressed, at, send);
        }
        if disposition == InputDisposition::DeferKey {
            self.inputs[index].prefix = Some((key, time, self.control.keyboard_focus()));
            return Ok(());
        }
        let send = forward(
            &mut self.inputs[index].keys,
            code,
            pressed,
            disposition == InputDisposition::Forward,
        );
        self.control.keyboard_input(key, state, time, send);
        Ok(())
    }

    pub(super) fn repeat_key(&mut self, now: Instant) -> Result<()> {
        for index in 0..self.inputs.len() {
            let Some(key) = self.inputs[index].repeat_due(now) else {
                continue;
            };
            self.control.select_seat(index);
            let result = self.update(Event::KeyboardKey {
                repeat: true,
                key: key.raw(),
                pressed: true,
                grabbed: self.control.keyboard_is_grabbed(),
            });
            self.control.select_seat(0);
            if result? == InputDisposition::Repeat {
                self.inputs[index].advance_repeat(key, now);
            } else {
                self.inputs[index].cancel_repeat(key);
            }
        }
        Ok(())
    }

    pub(super) fn motion(
        &mut self,
        position: [f64; 2],
        relative: Option<RelativeMotionEvent>,
        time: u32,
    ) -> Result<()> {
        if !position.iter().all(|v| v.is_finite()) {
            return Err("nonfinite input coordinates".into());
        }
        let grabbed = self.control.pointer_is_grabbed();
        let (viewport, _) = self.input_target();
        let primary = self.control.selected_seat() == 0;
        let desktop = &mut self.desktop;
        let old_output = desktop.active;
        let mut position = position;
        let delta = relative.as_ref().map(|e| [e.delta.x, e.delta.y]);
        if primary && !grabbed && delta.is_some() && !self.management.active() {
            let mut id = desktop.active_output();
            let mut x = position[0];
            while id > 0 && x < 0. {
                let Some(left) = (0..id).rev().find(|&i| desktop.outputs[i].connected) else {
                    break;
                };
                id = left;
                x += f64::from(desktop.views[&desktop.outputs[id].viewport].size[0]);
            }
            while id + 1 < desktop.outputs.len()
                && x >= f64::from(desktop.views[&desktop.outputs[id].viewport].size[0])
            {
                let Some(right) =
                    (id + 1..desktop.outputs.len()).find(|&i| desktop.outputs[i].connected)
                else {
                    break;
                };
                x -= f64::from(desktop.views[&desktop.outputs[id].viewport].size[0]);
                id = right;
            }
            let id = desktop.outputs[id].viewport;
            if id != desktop.active && self.wm.can_switch_viewport() {
                desktop.active = id;
                desktop.dirty = true;
                position[0] = x;
            }
        }
        let size = desktop.views[&if primary { desktop.active } else { viewport }].size;
        let position = [0, 1].map(|i| position[i].clamp(0., f64::from(size[i]).next_down()));
        if old_output != desktop.active {
            self.switched_output()?;
        }
        let disposition = self.update(Event::PointerMotion {
            position,
            delta,
            grabbed: grabbed || (self.control.selected_seat() == 0 && self.management.active()),
        })?;
        if !grabbed && disposition == InputDisposition::Consume {
            return Ok(());
        }
        self.set_pointer(position);
        self.repoint(time)?;
        if let Some(event) = relative {
            self.control.pointer_relative_motion(&event);
        }
        Ok(())
    }

    pub(super) fn button(&mut self, button: u32, pressed: bool, time: u32) -> Result<()> {
        let index = self.control.selected_seat();
        let target = self.hit()?;
        let grabbed = self.control.pointer_is_grabbed();
        let disposition = self.update(Event::PointerButton {
            button,
            pressed,
            window: target.as_ref().and_then(|hit| hit.window),
            grabbed,
        })?;
        let send = forward(
            &mut self.inputs[index].buttons,
            button,
            pressed,
            grabbed || (disposition == InputDisposition::Forward && target.is_some()),
        );
        if send {
            self.point(target.clone(), time);
            if pressed
                && !grabbed
                && !self.control.keyboard_is_grabbed()
                && let Some(root) = target.as_ref().and_then(|hit| hit.layer.as_ref())
                && self.desktop.views[&self.input_target().0].focusable_layer(root)
                && self.desktop.views[&self.input_target().0]
                    .exclusive_layer()
                    .is_none()
            {
                self.remember_focus(Some(root.clone()));
                self.set_focus(Some(root.clone()));
            }
            self.control.pointer_button(button, pressed, time);
        }
        if !pressed {
            self.point(self.hit()?, time);
        }
        Ok(())
    }

    fn hit(&self) -> Result<Option<Hit>> {
        let (id, pointer) = self.input_target();
        let layout = self
            .wm
            .layout(&self.desktop.view_for(&self.control, id), Instant::now());
        self.desktop.hit_on(
            &layout,
            self.control.implicit_grab_surface().as_ref(),
            pointer,
            id,
        )
    }

    pub(crate) fn repoint(&mut self, time: u32) -> Result<()> {
        self.point(self.hit()?, time);
        Ok(())
    }

    fn point(&mut self, hit: Option<Hit>, time: u32) {
        let index = self.control.selected_seat();
        self.inputs[index].time = time;
        if hit == self.inputs[index].last_hit
            && self.control.pointer_focus().as_ref() == hit.as_ref().map(|h| &h.surface)
        {
            return;
        }
        let target = hit.as_ref().map(|hit| (hit.surface.clone(), hit.local));
        self.control
            .pointer_motion(self.input_target().1, target, time);
        self.inputs[index].last_hit = hit;
    }

    // A stationary pointer can cross a boundary while a client or the camera moves.
    pub fn refresh_pointer(&mut self, layout: &Layout) -> Result<()> {
        let index = self.control.selected_seat();
        if self.inputs[index].buttons.values().any(|forward| !forward) {
            return Ok(());
        }
        let hit = self
            .desktop
            .hit(layout, self.control.implicit_grab_surface().as_ref())?;
        self.point(hit, self.inputs[index].time);
        Ok(())
    }
}

fn axis_frame(
    event: &impl PointerAxisEvent<LibinputInputBackend>,
) -> Result<([f64; 2], AxisFrame)> {
    let source = event.source();
    let mut frame = AxisFrame::new(event.time_msec()).source(source);
    let mut amount = [0.; 2];
    for (i, axis) in [Axis::Horizontal, Axis::Vertical].into_iter().enumerate() {
        let steps = event.amount_v120(axis);
        let Some(value) = event.amount(axis).or_else(|| steps.map(|v| v * 15. / 120.)) else {
            continue;
        };
        if !value.is_finite()
            || steps.is_some_and(|v| !(i32::MIN as f64..=i32::MAX as f64).contains(&v))
        {
            return Err("invalid scroll amount".into());
        }
        amount[i] = value;
        frame = frame.relative_direction(axis, event.relative_direction(axis));
        if source == AxisSource::Finger && value == 0. {
            frame = frame.stop(axis);
        } else {
            frame = frame.value(axis, value);
            if let Some(v) = steps {
                frame = frame.v120(axis, v.round() as i32);
            }
        }
    }
    Ok((amount, frame))
}
