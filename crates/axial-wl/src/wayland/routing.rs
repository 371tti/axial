// A client may bind input devices on only one wl_seat. Keep the actual Seat
// (focus, grabs, keys and serials) and change only the recipient's wire devices.
use super::{ClientId, ClientState, ProtocolState, Seat, WaylandControl, WlSurface};
use smithay::{
    backend::input::KeyState,
    desktop::PopupKind,
    input::{
        keyboard::{KeyboardTarget, KeysymHandle, ModifiersState},
        pointer::*,
    },
    reexports::wayland_server::{Client, Resource},
    utils::{IsAlive, SERIAL_COUNTER, Serial},
    wayland::seat::WaylandFocus,
};
use std::borrow::Cow;

type Input = Seat<ProtocolState>;

#[derive(Clone)]
pub(super) struct Route {
    client: Client,
    source: Input,
    wire: Input,
}

impl ProtocolState {
    pub(super) fn destination(&self, surface: &WlSurface, source: &Input) -> Option<Input> {
        if self.routes.is_empty() {
            return Some(source.clone());
        }
        match surface.client().and_then(|c| self.routes.get(&c.id())) {
            Some(route) => (source == &route.source).then(|| route.wire.clone()),
            None => Some(source.clone()),
        }
    }

    pub(super) fn input_seat(&self, wire: Input, client: &ClientId) -> Input {
        if let Some(route) = self.routes.get(client)
            && route.wire == wire
        {
            return route.source.clone();
        }
        wire
    }
}

impl WaylandControl {
    fn single_input(&self, client: &Client) -> Option<usize> {
        let mut seats = self.inputs.iter().enumerate().filter(|(_, seat)| {
            seat.get_pointer()
                .expect("seat provides a pointer")
                .client_pointers(client)
                .next()
                .is_some()
                || seat
                    .get_keyboard()
                    .expect("seat provides a keyboard")
                    .client_keyboards(client)
                    .next()
                    .is_some()
        });
        let (index, _) = seats.next()?;
        seats.next().is_none().then_some(index)
    }

    /// Only called for a forwarded window press, before starting its ClickGrab.
    pub fn claim_input(
        &mut self,
        surface: &WlSurface,
        time: u32,
        idle: impl Fn(usize) -> bool,
    ) -> bool {
        let Some(client) = surface.client() else {
            return false;
        };
        if self
            .lock_id()
            .is_some_and(|id| id.same_client_as(&surface.id()))
        {
            return true;
        }
        let Some(wire) = self.single_input(&client) else {
            return true;
        };
        let old = self.state.routes.get(&client.id()).map_or(wire, |route| {
            self.inputs
                .iter()
                .position(|s| *s == route.source)
                .expect("route source is registered")
        });
        let next = self.selected;
        if old == next {
            return true;
        }
        let same = |focus: &Target| focus.0.id().same_client_as(&surface.id());
        for i in [old, next] {
            let seat = &self.inputs[i];
            let keyboard = seat.get_keyboard().expect("seat provides a keyboard");
            let pointer = seat.get_pointer().expect("seat provides a pointer");
            if (i == next
                || keyboard.current_focus().as_ref().is_some_and(same)
                || pointer.current_focus().as_ref().is_some_and(same))
                && (!idle(i) || pointer.is_grabbed() || super::ime::blocks_focus(&keyboard))
            {
                return false;
            }
        }

        // End the old stream first. Re-enter the clicked surface even when
        // the new seat had already focused it on hover or via a WM shortcut.
        let focus = self.keyboard.current_focus().filter(same);
        for i in [old, next] {
            let seat = &self.inputs[i];
            let keyboard = seat.get_keyboard().expect("seat provides a keyboard");
            if keyboard.current_focus().as_ref().is_some_and(same) {
                keyboard.set_focus(&mut self.state, None, SERIAL_COUNTER.next_serial());
            }
            let pointer = seat.get_pointer().expect("seat provides a pointer");
            if pointer.current_focus().as_ref().is_some_and(same) {
                let event = MotionEvent {
                    location: pointer.current_location(),
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                };
                pointer.motion(&mut self.state, None, &event);
                pointer.frame(&mut self.state);
            }
        }
        if next == wire {
            self.state.routes.remove(&client.id());
        } else {
            self.state.routes.insert(
                client.id(),
                Route {
                    client,
                    source: self.inputs[next].clone(),
                    wire: self.inputs[wire].clone(),
                },
            );
        }
        if focus.is_some() {
            self.keyboard
                .set_focus(&mut self.state, focus, SERIAL_COUNTER.next_serial());
        }
        true
    }

    pub fn release_routes(&mut self) {
        let released: Vec<_> = self
            .state
            .routes
            .iter()
            .filter(|(_, r)| r.source == self.inputs[self.selected])
            .map(|(id, _)| id.clone())
            .collect();
        for client in released {
            self.end_route(&client);
        }
    }

    pub(super) fn refresh_route(&mut self, client: &ClientId) {
        if let Some(route) = self.state.routes.get(client)
            && self
                .single_input(&route.client)
                .is_none_or(|i| self.inputs[i] != route.wire)
        {
            self.end_route(client);
        }
    }

    fn end_route(&mut self, id: &ClientId) {
        let route = self.state.routes[id].clone();
        let belongs = |target: &Target| target.0.client().as_ref() == Some(&route.client);
        // A client can start using a second seat while it still has focus.
        // Close only the projected stream, leaving its new native devices alone.
        if let Some(target) = route
            .source
            .get_keyboard()
            .expect("seat provides a keyboard")
            .current_focus()
            .filter(belongs)
        {
            target.keyboard_leave(&route.wire, &route.client, SERIAL_COUNTER.next_serial());
        }
        if let Some(target) = route
            .source
            .get_pointer()
            .expect("seat provides a pointer")
            .current_focus()
            .filter(belongs)
        {
            let time = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                .now()
                .as_millis();
            PointerTarget::leave(
                &target,
                &route.source,
                &mut self.state,
                SERIAL_COUNTER.next_serial(),
                time,
            );
        }
        // A muted focus never received enter. Discard it before allowing
        // native keys, so the next focus change starts a fresh stream.
        let keyboard = route.wire.get_keyboard().expect("seat provides a keyboard");
        if keyboard.current_focus().as_ref().is_some_and(belongs) {
            keyboard.set_focus(&mut self.state, None, SERIAL_COUNTER.next_serial());
        }
        self.state.routes.remove(id);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Target(pub WlSurface);

impl From<PopupKind> for Target {
    fn from(popup: PopupKind) -> Self {
        Self(popup.into())
    }
}

impl IsAlive for Target {
    fn alive(&self) -> bool {
        self.0.is_alive()
    }
}

impl WaylandFocus for Target {
    fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        Some(Cow::Borrowed(&self.0))
    }
}

impl Target {
    fn keyboard_leave(&self, wire: &Input, client: &Client, serial: Serial) {
        for kbd in wire
            .get_keyboard()
            .expect("seat provides a keyboard")
            .client_keyboards(client)
        {
            kbd.leave(serial.into(), &self.0);
        }
    }

    fn pointer_leave(&self, wire: &Input, client: &Client, serial: Serial) {
        for ptr in wire
            .get_pointer()
            .expect("seat provides a pointer")
            .client_pointers(client)
        {
            ptr.leave(serial.into(), &self.0);
            if ptr.version() >= 5 {
                ptr.frame();
            }
        }
    }
}

impl KeyboardTarget<ProtocolState> for Target {
    fn enter(
        &self,
        seat: &Input,
        state: &mut ProtocolState,
        keys: Vec<KeysymHandle<'_>>,
        serial: Serial,
    ) {
        let Some(wire) = state.destination(&self.0, seat) else {
            return;
        };
        // Keep text-input focus on the source. Entering the wire Seat's
        // keyboard here would deactivate an unrelated IME (possibly the lock screen).
        if wire != *seat
            && let Some(client) = self.0.client()
        {
            for kbd in wire
                .get_keyboard()
                .expect("seat provides a keyboard")
                .client_keyboards(&client)
            {
                let pressed = keys
                    .iter()
                    .flat_map(|k| (k.raw_code().raw() - 8).to_ne_bytes())
                    .collect();
                kbd.enter(serial.into(), &self.0, pressed);
            }
        }
        KeyboardTarget::enter(&self.0, seat, state, keys, serial);
    }

    fn leave(&self, seat: &Input, state: &mut ProtocolState, serial: Serial) {
        let Some(wire) = state.destination(&self.0, seat) else {
            return;
        };
        if wire != *seat
            && let Some(client) = self.0.client()
        {
            self.keyboard_leave(&wire, &client, serial);
        }
        if let Some(enter) = state.pointer_enters.get(seat) {
            enter.release_constraint();
        }
        KeyboardTarget::leave(&self.0, seat, state, serial);
    }

    fn key(
        &self,
        seat: &Input,
        state: &mut ProtocolState,
        key: KeysymHandle<'_>,
        value: KeyState,
        serial: Serial,
        time: u32,
    ) {
        if let Some(wire) = state.destination(&self.0, seat) {
            self.0.key(&wire, state, key, value, serial, time);
        }
    }

    fn modifiers(
        &self,
        seat: &Input,
        state: &mut ProtocolState,
        mods: ModifiersState,
        serial: Serial,
    ) {
        if let Some(wire) = state.destination(&self.0, seat) {
            self.0.modifiers(&wire, state, mods, serial);
        }
    }
}

macro_rules! forward_pointer {
    ($($event:ident($($arg:ident: $ty:ty),*);)*) => {$(
        fn $event(&self, seat: &Input, state: &mut ProtocolState, $($arg: $ty),*) {
            if let Some(wire) = state.destination(&self.0, seat) {
                PointerTarget::$event(&self.0, &wire, state, $($arg),*);
            }
        }
    )*};
}

impl PointerTarget<ProtocolState> for Target {
    fn enter(&self, seat: &Input, state: &mut ProtocolState, event: &MotionEvent) {
        let Some(wire) = state.destination(&self.0, seat) else {
            return;
        };
        state.pointer_enters.insert(
            seat.clone(),
            super::warp::Enter {
                wire: wire.get_pointer().expect("seat provides a pointer"),
                serial: event.serial,
                surface: self.0.clone(),
                pending: None,
            },
        );
        if wire == *seat {
            PointerTarget::enter(&self.0, seat, state, event);
        } else if let Some(client) = self.0.client() {
            // Preserve the wire Seat's cursor serial and focus.
            let scale = client
                .get_data::<ClientState>()
                .expect("client has initialized protocol state")
                .compositor
                .client_scale();
            let p = event.location;
            for ptr in wire
                .get_pointer()
                .expect("seat provides a pointer")
                .client_pointers(&client)
            {
                ptr.enter(event.serial.into(), &self.0, p.x * scale, p.y * scale);
            }
        }
    }

    fn leave(&self, seat: &Input, state: &mut ProtocolState, serial: Serial, time: u32) {
        let Some(wire) = state.destination(&self.0, seat) else {
            return;
        };
        let enter = state.pointer_enters.remove(seat);
        // Smithay 0.7 deactivates even a pending constraint on leave, which
        // would consume a one-shot lock before the first relative motion.
        if wire == *seat && !enter.as_ref().is_some_and(|e| e.constraint_pending()) {
            PointerTarget::leave(&self.0, seat, state, serial, time);
        } else if let Some(client) = self.0.client() {
            if let Some(enter) = enter {
                enter.release_constraint();
            }
            super::gestures::cancel(state, &self.0, &wire, serial, time);
            self.pointer_leave(&wire, &client, serial);
        }
    }

    forward_pointer! {
        motion(event: &MotionEvent);
        relative_motion(event: &RelativeMotionEvent);
        button(event: &ButtonEvent);
        axis(frame: AxisFrame);
        frame();
        gesture_swipe_begin(event: &GestureSwipeBeginEvent);
        gesture_swipe_update(event: &GestureSwipeUpdateEvent);
        gesture_swipe_end(event: &GestureSwipeEndEvent);
        gesture_pinch_begin(event: &GesturePinchBeginEvent);
        gesture_pinch_update(event: &GesturePinchUpdateEvent);
        gesture_pinch_end(event: &GesturePinchEndEvent);
        gesture_hold_begin(event: &GestureHoldBeginEvent);
        gesture_hold_end(event: &GestureHoldEndEvent);
    }
}
