use axial_management::keys::vt_number;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        input::{
            AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event as _, GestureBeginEvent,
            GestureEndEvent, GesturePinchUpdateEvent as _, GestureSwipeUpdateEvent as _,
            InputEvent, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
            PointerMotionEvent,
        },
        libinput::LibinputInputBackend,
    },
    input::{
        keyboard::Keycode,
        pointer::{self, AxisFrame, RelativeMotionEvent},
    },
    reexports::{input::Device, wayland_server::protocol::wl_surface::WlSurface},
};

use crate::{Layout, Result, draw::Hit, runtime::Runtime};
use axial_core::{Event, InputDisposition, WindowId};
use axial_wm::WindowManager;

mod devices;
pub(super) use devices::DeviceRoutes;

pub(super) struct Input {
    // Underlying toplevel, retained while a layer has keyboard focus.
    pub(super) window: Option<WindowId>,
    pub(super) cursor_motion: Option<crate::draw::CursorMotion>,
    keys: HashMap<u32, bool>,
    pub(super) close_hold: Option<crate::runtime::CloseHold>,
    prefix: Option<(Keycode, u32, Option<WlSurface>)>,
    buttons: HashMap<u32, bool>,
    last_hit: Option<Hit>,
    pub(super) hover: Option<(usize, WlSurface)>,
    gesture: Option<Device>,
    time: u32,
    // One stack per axis, plus a separate repeat group for other shortcuts.
    repeats: [Vec<KeyRepeat>; 3],
    repeat_delay: Duration,
    repeat_interval: Option<Duration>,
}

#[derive(Clone, Copy)]
struct KeyRepeat {
    key: Keycode,
    next: Instant,
}

impl Input {
    pub(super) fn idle(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_empty()
    }

    pub(super) fn key_down(&self, code: u32) -> bool {
        self.keys.contains_key(&code)
    }

    pub(super) fn button_down(&self, code: u32) -> bool {
        self.buttons.contains_key(&code)
    }

    fn ctrl_alt(&self) -> bool {
        let held = |key| self.keys.contains_key(&key);
        (held(37) || held(105)) && (held(64) || held(108))
    }

    pub(super) fn new(repeat_delay_ms: i32, repeat_rate: i32) -> Self {
        let mut input = Self {
            window: None,
            keys: HashMap::new(),
            close_hold: None,
            cursor_motion: None,
            prefix: None,
            buttons: HashMap::new(),
            last_hit: None,
            hover: None,
            gesture: None,
            time: 0,
            repeats: Default::default(),
            repeat_delay: Duration::ZERO,
            repeat_interval: None,
        };
        input.set_repeat(repeat_delay_ms, repeat_rate);
        input
    }

    pub(super) fn set_repeat(&mut self, delay: i32, rate: i32) {
        self.repeat_delay = Duration::from_millis(delay as u64);
        self.repeat_interval =
            (rate > 0).then(|| Duration::from_nanos((1_000_000_000 / rate as u64).max(1)));
    }

    pub(super) fn arm_close(&mut self, id: WindowId) {
        self.close_hold = Some(crate::runtime::CloseHold::new(
            id,
            Instant::now() + self.repeat_delay,
        ));
    }

    pub(super) fn key_deadline(&self) -> Option<Instant> {
        self.repeats
            .iter()
            .filter_map(|keys| keys.last().map(|r| r.next))
            .chain(self.close_hold.as_ref().map(|hold| hold.next))
            .min()
    }

    fn track_repeat(
        &mut self,
        key: Keycode,
        pressed: bool,
        decision: InputDisposition,
        now: Instant,
    ) {
        if self.repeat_interval.is_none() {
            return;
        }
        if decision == InputDisposition::EndDirections {
            self.repeats[0].clear();
            self.repeats[1].clear();
        }
        if !pressed {
            for keys in &mut self.repeats {
                keys.retain(|r| r.key != key);
            }
            return;
        }
        let group = match decision {
            InputDisposition::Repeat => 2,
            InputDisposition::RepeatDirection(axis) => axis,
            _ => return,
        };
        self.repeats[group].push(KeyRepeat {
            key,
            next: now + self.repeat_delay,
        });
    }

    fn due(&mut self, now: Instant) -> [Option<Keycode>; 3] {
        self.repeats.each_mut().map(|keys| {
            let active = keys.last_mut()?;
            if active.next > now {
                return None;
            }
            active.next = now
                + self
                    .repeat_interval
                    .expect("key repeat is active only when a repeat interval is configured");
            Some(active.key)
        })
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

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn reset_input(&mut self, seat: usize) -> Result<()> {
        let time = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .as_millis();
        self.with_seat(seat, |rt| {
            rt.cancel_input(time)?;
            rt.control.reset_activation();
            rt.control.release_routes(axial_wl::RouteChange::Reset);
            Ok(())
        })
    }

    pub(super) fn cancel_input(&mut self, time: u32) -> Result<()> {
        let seat = self.control.selected_seat();
        self.control.cancel_recording();
        self.control.release_grabs(time);
        let input = &mut self.inputs[seat];
        input.prefix = None;
        input.last_hit = None;
        input.hover = None;
        input.gesture = None;
        input.repeats = Default::default();
        input.close_hold = None;
        let keys = std::mem::take(&mut input.keys);
        let buttons = std::mem::take(&mut input.buttons);
        for (code, sent) in keys {
            if let Some(portal) = &mut self.portal {
                portal.release(seat, code, time);
            }
            if sent {
                self.control
                    .keyboard_input(code.into(), KeyState::Released, time);
            }
            if self.greeter.is_none() {
                self.update(Event::KeyboardKey {
                    key: code,
                    pressed: false,
                    repeat: false,
                    grabbed: true,
                })?;
            }
        }
        if !buttons.is_empty() {
            for (button, sent) in buttons {
                if sent {
                    self.control.pointer_button(button, false, time);
                }
            }
            self.update(Event::PointerCancel)?;
        }
        Ok(())
    }

    pub(super) fn lock_focus(&mut self) {
        let (viewport, pos) = self.input_target();
        let output = self
            .desktop
            .output_for(viewport)
            .expect("Session lock focus requires a physical output for the active viewport");
        let target = self
            .control
            .lock_surface(output)
            .filter(|s| self.desktop.surfaces.contains_key(s));
        if self.control.keyboard_focus() != target {
            self.control.focus(target.clone());
        }
        if self.control.pointer_focus() != target {
            let time = self.inputs[self.control.selected_seat()].time;
            self.control
                .pointer_motion(pos, target.map(|s| (s, pos)), time, None);
        }
    }

    // Input processing can itself trigger a focus change on another seat.
    // Always restore the caller's seat, including when the action returns an error.
    pub(super) fn with_seat<T>(&mut self, index: usize, action: impl FnOnce(&mut Self) -> T) -> T {
        let previous = self.control.selected_seat();
        if previous == index {
            return action(self);
        }
        self.control.select_seat(index);
        let result = action(self);
        self.control.select_seat(previous);
        result
    }

    fn input_event(&mut self, event: InputEvent<LibinputInputBackend>) -> Result<()> {
        let index = self.control.selected_seat();
        match event {
            InputEvent::Keyboard { event } => {
                let state = event.state();
                let code = event.key_code().raw();
                // Only physical devices may switch the host VT, even during a grab.
                if let Some(vt) = vt_number(code) {
                    let input = &self.inputs[index];
                    if state == KeyState::Pressed
                        && input.ctrl_alt()
                        && !self.control.recording_shortcut()
                    {
                        self.pending_vt = Some(vt);
                        return Ok(());
                    }
                    if state == KeyState::Released
                        && !input.keys.contains_key(&code)
                        && !input.prefix.as_ref().is_some_and(|(k, ..)| k.raw() == code)
                    {
                        return Ok(());
                    }
                }
                self.key(event.key_code(), state, event.time_msec())?;
            }
            InputEvent::PointerMotion { event } => {
                let delta = event.delta();
                let [x, y] = self.input_target().1;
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
                let [w, h] = self.desktop.views[&self.input_target().0].size;
                let pos = event.position_transformed((w as i32, h as i32).into());
                self.motion([pos.x, pos.y], None, event.time_msec())?;
            }
            InputEvent::PointerButton { event } => {
                let pressed = event.state() == ButtonState::Pressed;
                self.button(event.button_code(), pressed, event.time_msec())?;
            }
            InputEvent::PointerAxis { event } => {
                let (amount, frame) = axis_frame(&event)?;
                self.axis(amount, frame, event.time_msec())?;
            }
            InputEvent::GestureSwipeBegin { event } if self.begin_gesture(&event)? => {
                self.control
                    .gesture_swipe_begin(event.time_msec(), event.fingers());
            }
            InputEvent::GestureSwipeUpdate { event }
                if self.inputs[index].gesture == Some(event.device()) =>
            {
                self.control
                    .gesture_swipe_update(pointer::GestureSwipeUpdateEvent {
                        time: event.time_msec(),
                        delta: event.delta(),
                    });
            }
            InputEvent::GestureSwipeEnd { event } if self.end_gesture(&event.device()) => {
                self.control
                    .gesture_swipe_end(event.time_msec(), event.cancelled());
            }
            InputEvent::GesturePinchBegin { event } if self.begin_gesture(&event)? => {
                self.control
                    .gesture_pinch_begin(event.time_msec(), event.fingers());
            }
            InputEvent::GesturePinchUpdate { event }
                if self.inputs[index].gesture == Some(event.device()) =>
            {
                self.control
                    .gesture_pinch_update(pointer::GesturePinchUpdateEvent {
                        time: event.time_msec(),
                        delta: event.delta(),
                        scale: event.scale(),
                        rotation: event.rotation(),
                    });
            }
            InputEvent::GesturePinchEnd { event } if self.end_gesture(&event.device()) => {
                self.control
                    .gesture_pinch_end(event.time_msec(), event.cancelled());
            }
            InputEvent::GestureHoldBegin { event } if self.begin_gesture(&event)? => {
                self.control
                    .gesture_hold_begin(event.time_msec(), event.fingers());
            }
            InputEvent::GestureHoldEnd { event } if self.end_gesture(&event.device()) => {
                self.control
                    .gesture_hold_end(event.time_msec(), event.cancelled());
            }
            _ => {}
        }
        Ok(())
    }

    // libinput serializes gestures per device. The protocol requires one
    // gesture across all touchpads sharing the physical pointer.
    fn begin_gesture(
        &mut self,
        event: &impl GestureBeginEvent<LibinputInputBackend>,
    ) -> Result<bool> {
        let index = self.control.selected_seat();
        if self.inputs[index].gesture.is_some() {
            return Ok(false);
        }
        self.repoint(event.time_msec())?;
        self.inputs[index].gesture = Some(event.device());
        Ok(true)
    }

    fn end_gesture(&mut self, device: &Device) -> bool {
        self.inputs[self.control.selected_seat()]
            .gesture
            .take_if(|active| active == device)
            .is_some()
    }

    pub(super) fn axis(&mut self, amount: [f64; 2], frame: AxisFrame, time: u32) -> Result<()> {
        self.control.input_activity();
        if self.input_locked() {
            self.control.pointer_axis(frame);
            return Ok(());
        }
        let grabbed = self.control.pointer_is_grabbed();
        let disposition = self.update(Event::PointerAxis {
            horizontal: amount[0],
            vertical: amount[1],
            grabbed: grabbed || self.management.active(self.control.selected_seat()),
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
        self.control.input_activity();
        let index = self.control.selected_seat();
        let code = key.raw();
        let pressed = state == KeyState::Pressed;
        // The login UI owns the keyboard. No WM bindings, repeats, portals
        // or compositor exit chord may consume keys before authentication.
        if self.greeter.is_some() {
            self.forward_key(key, state, time, true);
            return Ok(());
        }
        if !pressed && let Some(portal) = &mut self.portal {
            portal.release(index, code, time);
        }
        // Only an uninterrupted chord can escalate. Repeat events must never
        // restart a hold or issue close requests against a new focus.
        if pressed && self.inputs[index].keys.get(&code) == Some(&false) {
            return Ok(());
        }
        self.inputs[index].close_hold = None;
        if !self.control.locked()
            && (!pressed || !self.inputs[index].keys.contains_key(&code))
            && self.control.record_key(code - 8, pressed)
        {
            forward(&mut self.inputs[index].keys, code, pressed, false);
            return Ok(());
        }
        if self.input_locked() {
            if self.control.any_keyboard_grab() {
                self.control.release_grabs(time);
                self.control.reset_activation();
                self.lock_focus();
            }
            self.forward_key(key, state, time, true);
            return Ok(());
        }
        // Inhibited presses bypass all WM bindings, including media keys.
        // Releases still clear any bindings held before the focus change.
        let inhibited = pressed && self.control.shortcuts_inhibited();
        let keys = &self.inputs[index].keys;
        if self.physical_seats.contains(&index)
            && pressed
            && code == 9
            && self.inputs[index].ctrl_alt()
            && (!inhibited || keys.contains_key(&50) || keys.contains_key(&62))
        {
            self.stop = true;
            return Ok(());
        }
        if inhibited {
            self.forward_key(key, state, time, true);
            return Ok(());
        }
        let grabbed = self.control.keyboard_is_grabbed()
            || self.management.active(self.control.selected_seat());
        let disposition = self.update(Event::KeyboardKey {
            repeat: false,
            key: code,
            pressed,
            grabbed,
        })?;
        self.inputs[index].track_repeat(key, pressed, disposition, Instant::now());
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
            if send {
                self.control.keyboard_input(prefix, KeyState::Pressed, at);
            }
        }
        if disposition == InputDisposition::DeferKey {
            // A deferred key is held even before we decide whether to replay it.
            self.inputs[index].keys.insert(code, false);
            self.inputs[index].prefix = Some((key, time, self.control.keyboard_focus()));
            return Ok(());
        }
        let activated = pressed
            && !self.control.locked()
            && !grabbed
            && disposition == InputDisposition::Forward
            && !self.inputs[index].keys.contains_key(&code)
            && self.portal.as_mut().is_some_and(|portal| {
                portal.press(index, self.wm.shortcut_modifiers(index), code, time)
            });
        self.forward_key(
            key,
            state,
            time,
            disposition == InputDisposition::Forward && !activated,
        );
        Ok(())
    }

    fn forward_key(&mut self, key: Keycode, state: KeyState, time: u32, deliver: bool) {
        let keys = &mut self.inputs[self.control.selected_seat()].keys;
        // Smithay updates XKB even for intercepted keys. A focus change during
        // Mod+C would give the panel a held Super without its matching release.
        if forward(keys, key.raw(), state == KeyState::Pressed, deliver) {
            self.control.keyboard_input(key, state, time);
        }
    }

    pub(super) fn repeat_key(&mut self, now: Instant) -> Result<()> {
        for index in 0..self.inputs.len() {
            for key in self.inputs[index].due(now).into_iter().flatten() {
                self.with_seat(index, |rt| {
                    rt.update(Event::KeyboardKey {
                        repeat: true,
                        key: key.raw(),
                        pressed: true,
                        grabbed: rt.control.keyboard_is_grabbed() || rt.management.active(index),
                    })
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn warp_pointer(&mut self, surface: WlSurface, local: [f64; 2]) -> Result<()> {
        let seat = self.control.selected_seat();
        let grab = self.control.implicit_grab_surface();
        if self.input_locked()
            || self.management.active(seat)
            || self.inputs[seat].buttons.values().any(|sent| !sent)
            || (self.control.pointer_is_grabbed() && grab.as_ref() != Some(&surface))
        {
            return Ok(());
        }
        let (id, previous) = self.input_target();
        let layout = self
            .wm
            .layout(&self.desktop.view_for(&self.control, id), Instant::now());
        let Some(hit) = self
            .desktop
            .hit_on(&layout, grab.as_ref(), None, previous, id, seat)?
            .filter(|hit| hit.surface == surface)
        else {
            return Ok(());
        };
        let position = [0, 1].map(|i| hit.rect[i] + local[i] * hit.scale[i]);
        let size = self.desktop.views[&id].size;
        if (0..2).any(|i| !(0.0..f64::from(size[i])).contains(&position[i])) {
            return Ok(());
        }
        // Even an implicit grab must not bypass the input region or warp
        // through another surface. A warp is not physical input or WM motion.
        if let Some(target) = self
            .desktop
            .hit_on(&layout, None, None, position, id, seat)?
            && target.surface == surface
        {
            self.set_pointer(position);
            let time = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                .now()
                .as_millis();
            self.point(Some(target), time);
        }
        Ok(())
    }

    fn drag_motion(&self, position: [f64; 2]) -> Option<Event> {
        let (root, offset) = self.control.dragged_toplevel()?;
        self.desktop.mapped(root).then_some(Event::WindowMoveTo {
            window: self.desktop.id(root)?,
            position,
            offset,
        })
    }

    pub(super) fn place_dragged_window(&mut self) -> Result<()> {
        if !self.input_locked()
            && let Some(event) = self.drag_motion(self.input_target().1)
        {
            self.update(event)?;
            self.repoint(self.inputs[self.control.selected_seat()].time)?;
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
        let (viewport, previous) = self.input_target();
        if position != previous {
            self.control.input_activity();
        }
        let index = self.control.selected_seat();
        let constrained = self.inputs[index].last_hit.as_ref().and_then(|hit| {
            self.control
                .constrain_pointer(&hit.surface, hit.rect, hit.scale, previous, position)
        });
        let mut position = constrained.unwrap_or(position);
        let delta = relative.as_ref().map(|e| [e.delta.x, e.delta.y]);
        if self.physical_seats.contains(&index)
            && !self.greeter.as_ref().is_some_and(|g| g.remote_input())
            && constrained.is_none()
            && !grabbed
            && delta.is_some()
            && !self.management.active(index)
        {
            let output = self.desktop.output_for(viewport).unwrap_or_else(|| {
                panic!(
                    "Pointer crossing from seat {index} requires an output for viewport {viewport}"
                )
            });
            let (id, local) = self.control.pointer_output(output, previous, position);
            let id = self.desktop.outputs[id].viewport;
            if id != viewport && self.wm.can_switch_viewport(index) {
                self.switch_output(id)?;
                position = local;
            }
        }
        let viewport = self.input_target().0;
        let size = self.desktop.views[&viewport].size;
        let position = [0, 1].map(|i| position[i].clamp(0., f64::from(size[i]).next_down()));
        if self.input_locked() {
            self.set_pointer(position);
            self.lock_focus();
            let target = self.control.keyboard_focus().map(|s| (s, position));
            self.control.pointer_motion(position, target, time, None);
            return Ok(());
        }
        let disposition =
            self.update(self.drag_motion(position).unwrap_or(Event::PointerMotion {
                position,
                delta,
                grabbed: grabbed || self.management.active(self.control.selected_seat()),
            }))?;
        if !grabbed && disposition == InputDisposition::Consume {
            return Ok(());
        }
        self.set_pointer(position);
        let hit = self.hit()?;
        if self.desktop.output_for(viewport).is_none() {
            self.inputs[index].hover = hit
                .as_ref()
                .filter(|h| self.control.grant_unshown(&h.surface))
                .map(|h| (viewport, h.surface.clone()));
        }
        self.point_motion(hit, time, relative.as_ref());
        Ok(())
    }

    pub(super) fn button(&mut self, button: u32, pressed: bool, time: u32) -> Result<()> {
        self.control.input_activity();
        if pressed {
            self.control.cancel_recording();
        }
        let index = self.control.selected_seat();
        if self.input_locked() {
            if forward(&mut self.inputs[index].buttons, button, pressed, true) {
                self.control.pointer_button(button, pressed, time);
            }
            return Ok(());
        }
        if !pressed {
            // The original press decides delivery. Finish the client grab before
            // the WM can move the camera, then hit-test the new scene.
            if forward(&mut self.inputs[index].buttons, button, false, false) {
                self.point(self.hit()?, time);
                self.control.pointer_button(button, false, time);
            }
            self.update(Event::PointerButtonRelease {
                button,
                last: self.inputs[index].buttons.is_empty(),
            })?;
            self.point(self.hit()?, time);
            return Ok(());
        }
        let target = self.hit()?;
        let grabbed = self.control.pointer_is_grabbed();
        let disposition = self.update(Event::PointerButtonPress {
            button,
            window: target.as_ref().and_then(|hit| hit.window),
            grabbed,
        })?;
        let deliver = grabbed || (disposition == InputDisposition::Forward && target.is_some());
        let allowed = if deliver
            && !grabbed
            && let Some(hit) = target.as_ref().filter(|hit| hit.window.is_some())
        {
            self.claim_input(&hit.surface, time)
        } else {
            deliver
        };
        let send = forward(&mut self.inputs[index].buttons, button, true, allowed);
        if send {
            self.point(target.clone(), time);
            if !grabbed
                && !self.control.keyboard_is_grabbed()
                && let Some(root) = target.as_ref().and_then(|hit| hit.layer.as_ref())
                && self.desktop.views[&self.input_target().0].focusable_layer(root, index)
                && self.desktop.views[&self.input_target().0]
                    .exclusive_layer(index)
                    .is_none()
            {
                self.set_focus(Some(root.clone()));
            }
            self.control.pointer_button(button, true, time);
        }
        Ok(())
    }

    fn hit(&self) -> Result<Option<Hit>> {
        let (id, pointer) = self.input_target();
        let layout = self.render_layout(id, Instant::now());
        self.hit_at(&layout, id, pointer)
    }

    fn hit_at(&self, layout: &Layout, id: usize, pointer: [f64; 2]) -> Result<Option<Hit>> {
        self.desktop.hit_on(
            layout,
            self.control.implicit_grab_surface().as_ref(),
            self.control
                .dragged_toplevel()
                .and_then(|(root, _)| self.desktop.id(root)),
            pointer,
            id,
            self.control.selected_seat(),
        )
    }

    pub(crate) fn repoint(&mut self, time: u32) -> Result<()> {
        if !self.input_locked() {
            self.point(self.hit()?, time);
        }
        Ok(())
    }

    fn point(&mut self, hit: Option<Hit>, time: u32) {
        self.point_motion(hit, time, None);
    }

    fn point_motion(
        &mut self,
        hit: Option<Hit>,
        time: u32,
        relative: Option<&RelativeMotionEvent>,
    ) {
        let index = self.control.selected_seat();
        self.inputs[index].time = time;
        let surface = hit.as_ref().map(|h| &h.surface);
        // A moving camera can change local coordinates even with a locked pointer.
        if hit == self.inputs[index].last_hit && self.control.pointer_focus().as_ref() == surface
            || surface.is_some_and(|s| self.control.pointer_locked_on(s))
        {
            if let Some(event) = relative {
                self.control.pointer_relative_motion(event);
            }
        } else {
            let target = hit.as_ref().map(|hit| (hit.surface.clone(), hit.local));
            self.control
                .pointer_motion(self.input_target().1, target, time, relative);
        }
        self.inputs[index].last_hit = hit;
    }

    // A stationary pointer can cross a boundary while a client or the camera moves.
    pub fn refresh_pointer(&mut self, layout: &Layout) -> Result<()> {
        let index = self.control.selected_seat();
        if self.inputs[index].buttons.values().any(|forward| !forward) {
            return Ok(());
        }
        let (id, pointer) = self.input_target();
        let hit = self.hit_at(layout, id, pointer)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_repeat_independently_and_restore_the_previous_key() {
        let mut input = Input::new(250, 20);
        let start = Instant::now();
        let [left, up, right] = [113u32, 111, 114].map(Keycode::from);
        for (axis, key) in [(0, left), (1, up), (0, right)] {
            input.track_repeat(key, true, InputDisposition::RepeatDirection(axis), start);
        }
        assert_eq!(input.due(start), [None; 3]);
        let now = start + Duration::from_millis(250);
        assert_eq!(input.due(now), [Some(right), Some(up), None]);
        input.track_repeat(right, false, InputDisposition::Forward, now);
        assert_eq!(
            input.due(now + Duration::from_millis(50)),
            [Some(left), Some(up), None]
        );
        input.track_repeat(133u32.into(), false, InputDisposition::EndDirections, now);
        assert_eq!(input.key_deadline(), None);
    }
}
