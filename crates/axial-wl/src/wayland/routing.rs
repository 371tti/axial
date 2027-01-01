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
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        backend::{ClientData, GlobalHandler, GlobalId, Handle, ObjectData, ObjectId},
        protocol::{
            wl_keyboard::WlKeyboard,
            wl_pointer::WlPointer,
            wl_seat::{self, WlSeat},
            wl_touch::WlTouch,
        },
    },
    utils::{IsAlive, SERIAL_COUNTER, Serial},
    wayland::{
        seat::{SeatGlobalData, SeatUserData, WaylandFocus},
        selection::data_device::{DataDeviceHandler, DataDeviceState},
    },
};
use std::{
    borrow::Cow,
    io,
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::Arc,
};

type Input = Seat<ProtocolState>;

pub(super) struct Binding {
    pub seat: usize,
    pub role: SeatRole,
}

pub(super) enum SeatRole {
    Layer(smithay::output::Output),
    InputMethod,
}

pub enum RouteChange {
    Viewport,
    Reset,
    ReturnSeat,
}

// Private clients bind their owner. Compatibility clients see one stable
// global even when the logical input source subsequently changes.
struct SingleSeat(GlobalId);

impl ClientState {
    fn single_view(&self) -> bool {
        self.binding.is_some()
            || matches!(
                self.role.get(),
                Some(super::ClientRole::SingleSeat | super::ClientRole::Xwayland)
            )
    }
}

pub(super) fn register_single_seat(display: &DisplayHandle, primary: GlobalId) {
    display
        .backend_handle()
        .create_global(WlSeat::interface(), 9, Arc::new(SingleSeat(primary)));
}

impl GlobalHandler<ProtocolState> for SingleSeat {
    fn can_view(&self, _: ClientId, data: &Arc<dyn ClientData>, _: GlobalId) -> bool {
        data.is::<super::XWaylandClientData>()
            || data
                .downcast_ref::<ClientState>()
                .is_some_and(ClientState::single_view)
    }

    fn bind(
        self: Arc<Self>,
        handle: &Handle,
        state: &mut ProtocolState,
        client: ClientId,
        _: GlobalId,
        object: ObjectId,
    ) -> Arc<dyn ObjectData<ProtocolState>> {
        let owner = state
            .routes
            .get(&client)
            .filter(|r| r.role().is_some())
            .map_or_else(
                || self.0.clone(),
                |r| {
                    r.source
                        .global()
                        .expect("private input route has no wl_seat global")
                },
            );
        handle
            .get_global_handler::<ProtocolState>(owner.clone())
            .expect("single-seat binding lost the owner's wl_seat global handler")
            .bind(handle, state, client, owner, object)
    }
}

impl GlobalDispatch<WlSeat, SeatGlobalData<Self>> for ProtocolState {
    fn can_view(client: Client, _: &SeatGlobalData<Self>) -> bool {
        ClientState::get(&client).is_none_or(|data| !data.single_view())
    }

    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        client: &Client,
        resource: New<WlSeat>,
        global: &SeatGlobalData<Self>,
        init: &mut DataInit<'_, Self>,
    ) {
        smithay::wayland::GlobalDispatch2::bind(global, state, display, client, resource, init)
    }
}

// Smithay sends enter inside get_keyboard if the native Seat already has focus.
// Retire any projected stream before it creates that device.
impl<U> super::forward::Forward<U> for WlKeyboard {}
impl<U> super::forward::Forward<U> for WlPointer {}
impl<U> super::forward::Forward<U> for WlTouch {}

impl Dispatch<WlSeat, SeatUserData<Self>> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        seat: &WlSeat,
        request: wl_seat::Request,
        data: &SeatUserData<Self>,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let device = match request {
            wl_seat::Request::GetKeyboard { .. } => Some(Project::Keyboard),
            wl_seat::Request::GetPointer { .. } => Some(Project::Pointer),
            _ => None,
        };
        if let Some(device) = device
            && let Some(route) = state.routes.get(&client.id())
            && route.projects(device)
            && !route.wire.owns(seat)
        {
            state.end_route(&client.id());
        }
        smithay::wayland::Dispatch2::request(data, state, client, seat, request, display, init);
        if let Some(route) = state.routes.get(&client.id())
            && route.wire.owns(seat)
        {
            // Only the newly created device needs the current focus.
            match device {
                Some(Project::Keyboard) if route.projects(Project::Keyboard) => {
                    route.keyboard_enter()
                }
                Some(Project::Pointer)
                    if matches!(route.project, Project::Pointer | Project::Both) =>
                {
                    route.pointer_enter(state)
                }
                _ => {}
            }
        }
    }

    fn destroyed(state: &mut Self, id: ClientId, seat: &WlSeat, data: &SeatUserData<Self>) {
        smithay::wayland::Dispatch2::destroyed(data, state, id, seat);
    }
}

impl DataDeviceHandler for ProtocolState {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device
    }

    #[cfg(axial_smithay)]
    fn drag_seat(&self, client: &Client, wire: Input) -> Input {
        if let Some(route) = self.routes.get(&client.id())
            && route.wire == wire
            && route.projects(Project::Pointer)
        {
            return route.source.clone();
        }
        wire
    }

    // GTK 3 can send the right input serial on the first Seat's data device.
    // Only redirect a write backed by this client's own, still focused input.
    #[cfg(axial_smithay)]
    fn selection_seat(
        &self,
        client: &Client,
        requested: &WlSeat,
        serial: Serial,
    ) -> Option<WlSeat> {
        let Some((seat, press)) = self
            .last_press
            .iter()
            .find(|(_, p)| p.matches(serial) || p.key_release == Some(serial))
        else {
            return Some(requested.clone());
        };
        if seat.owns(requested) {
            return Some(requested.clone());
        }
        if !press.current_for(&client.id())
            || self.lock.is_some() && !self.independent_seats.contains(seat)
            || self.destination(&press.focus, seat).is_none()
        {
            return None;
        }
        seat.client_seats(client).into_iter().next()
    }
}

#[derive(Clone)]
pub(super) struct Route {
    client: Client,
    pub(super) source: Input,
    pub(super) wire: Input,
    project: Project,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Project {
    Both,
    Keyboard,
    Text,
    Pointer,
}

struct Handoff {
    client: Client,
    old: usize,
    wire: usize,
    project: Project,
}

pub struct ClientInfo {
    pub single_seat: bool,
    pub input_owner: Option<(usize, Project)>,
    pub surfaces: usize,
}

impl ProtocolState {
    pub(super) fn destination(&self, surface: &WlSurface, source: &Input) -> Option<Input> {
        self.resolve(surface, source, Project::Keyboard)
    }
    pub(super) fn text_destination(&self, surface: &WlSurface, source: &Input) -> Option<Input> {
        self.resolve(surface, source, Project::Text)
    }
    fn resolve(&self, surface: &WlSurface, source: &Input, device: Project) -> Option<Input> {
        if self.routes.is_empty() {
            return Some(source.clone());
        }
        match surface.client().and_then(|c| self.routes.get(&c.id())) {
            Some(route) => (source == &route.source).then(|| {
                if route.projects(device) {
                    route.wire.clone()
                } else {
                    source.clone()
                }
            }),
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
    /// Install the source policy before the client can bind any devices.
    pub fn layer_socket(
        &mut self,
        viewport: usize,
        physical: Option<usize>,
    ) -> io::Result<OwnedFd> {
        let output = self.layer_output(viewport, physical).clone();
        self.owned_socket(self.selected, SeatRole::Layer(output))
    }

    pub(super) fn owned_socket(&mut self, seat: usize, role: SeatRole) -> io::Result<OwnedFd> {
        let (server, peer) = UnixStream::pair()?;
        let client = self.state.display.insert_client(
            server,
            Arc::new(ClientState {
                binding: Some(Binding { seat, role }),
                ..Default::default()
            }),
        )?;
        let source = self.inputs[seat].clone();
        self.clients.push_back(client.id());
        self.state.routes.insert(
            client.id(),
            Route {
                client,
                source: source.clone(),
                wire: source,
                project: Project::Both,
            },
        );
        Ok(peer.into())
    }

    fn shared_input(&self, client: &Client) -> Option<(usize, Project)> {
        // A restricted registry can only create devices on the primary Seat,
        // even when the client requests them after mapping its first window.
        if ClientState::get(client)?.single_view() {
            return Some((0, Project::Both));
        }
        // Count seats, not resources. Two matches suffice to disprove uniqueness.
        enum Devices {
            Absent,
            Single(usize),
            Multiple,
        }
        use Devices::*;
        let devices = |has: fn(&Input, &Client) -> bool| {
            let mut seats = self
                .inputs
                .iter()
                .enumerate()
                .filter_map(|(i, seat)| has(seat, client).then_some(i));
            match (seats.next(), seats.next()) {
                (None, _) => Absent,
                (Some(i), None) => Single(i),
                _ => Multiple,
            }
        };
        let has_keyboard = |seat: &Input, client: &Client| {
            seat.get_keyboard()
                .expect("shared input detection found a seat without a keyboard")
                .client_keyboards(client)
                .next()
                .is_some()
        };
        let keyboard = devices(has_keyboard);
        let pointer = devices(|seat, client| {
            seat.get_pointer()
                .expect("shared input detection found a seat without a pointer")
                .client_pointers(client)
                .next()
                .is_some()
        });
        match (keyboard, pointer) {
            (Single(k), Single(p)) if k == p => Some((k, Project::Both)),
            // A missing device can appear on the same Seat later.
            (Single(i), Absent) | (Absent, Single(i)) => Some((i, Project::Both)),
            (Single(k), Multiple) => Some((k, Project::Keyboard)),
            (Multiple, Single(p)) => Some((p, Project::Pointer)),
            // Clients can bind every keyboard but create a text input on only
            // one Seat. Move that field alone, leaving native keys alone.
            (Multiple, _) => {
                let wire = self.state.text.single_wire(client)?;
                let index = self.inputs.iter().position(|s| s == wire)?;
                has_keyboard(wire, client).then_some((index, Project::Text))
            }
            _ => None,
        }
    }

    fn input_owner(&self, client: &Client, wire: usize) -> usize {
        self.state.routes.get(&client.id()).map_or(wire, |route| {
            self.inputs
                .iter()
                .position(|s| *s == route.source)
                .expect("client input owner is absent from the registered seats")
        })
    }

    pub fn client_info(&self, surface: &WlSurface) -> Option<ClientInfo> {
        let client = surface.client()?;
        let data = ClientState::get(&client)?;
        Some(ClientInfo {
            single_seat: data.single_view(),
            input_owner: self
                .shared_input(&client)
                .map(|(wire, device)| (self.input_owner(&client, wire), device)),
            surfaces: data.surfaces.load(std::sync::atomic::Ordering::Relaxed),
        })
    }

    // Both WM preflight and the actual handoff use the same ownership rules.
    fn handoff(&self, surface: &WlSurface) -> Result<Option<Handoff>, &'static str> {
        let client = surface.client().ok_or("input client disconnected")?;
        if self
            .lock_id()
            .is_some_and(|id| id.same_client_as(&surface.id()))
        {
            return Ok(None);
        }
        if let Some(route) = self
            .state
            .routes
            .get(&client.id())
            .filter(|r| r.role().is_some())
        {
            return (route.source == self.inputs[self.selected])
                .then_some(None)
                .ok_or("input belongs to another seat");
        }
        let Some((wire, project)) = self.shared_input(&client) else {
            return Ok(None);
        };
        let old = self.input_owner(&client, wire);
        let next = self.selected;
        if old == next {
            return Ok(None);
        }
        let same = |focus: &Target| focus.0.id().same_client_as(&surface.id());
        for i in [old, next] {
            let seat = &self.inputs[i];
            let keyboard = seat
                .get_keyboard()
                .expect("input handoff cannot check pressed keys without a seat keyboard");
            let pointer = seat
                .get_pointer()
                .expect("input handoff cannot check grabs without a seat pointer");
            // The incoming Seat may be holding the focus shortcut itself.
            let focused = keyboard.current_focus().as_ref().is_some_and(same);
            if (i == old
                && focused
                && (!keyboard.pressed_keys().is_empty() || self.state.text.queued_keys(seat)))
                || ((i == next || focused) && super::ime::blocks_focus(&keyboard))
                || ((i == next || pointer.current_focus().as_ref().is_some_and(same))
                    && pointer.is_grabbed())
            {
                return Err("input is busy on another seat");
            }
        }
        Ok(Some(Handoff {
            client,
            old,
            wire,
            project,
        }))
    }

    pub fn can_claim_input(&self, surface: &WlSurface) -> bool {
        self.handoff(surface).is_ok()
    }

    // Automatic refocus after a removal must not displace another user's focus.
    pub fn can_restore_input(&self, surface: &WlSurface) -> bool {
        self.handoff(surface).is_ok_and(|change| {
            change.is_none_or(|h| {
                !self
                    .keyboard_focus_for(h.old)
                    .is_some_and(|root| root.id().same_client_as(&surface.id()))
            })
        })
    }

    /// End the previous stream before entering through the new seat.
    /// Return the displaced seat so Core can retire its remembered focus.
    pub fn claim_input(
        &mut self,
        surface: &WlSurface,
        time: u32,
    ) -> Result<Option<usize>, &'static str> {
        let Some(Handoff {
            client,
            old,
            wire,
            project,
        }) = self.handoff(surface)?
        else {
            return Ok(None);
        };
        let next = self.selected;
        let same = |focus: &Target| focus.0.id().same_client_as(&surface.id());
        let focus = self.keyboard.current_focus().filter(same);
        for i in [old, next] {
            let seat = &self.inputs[i];
            let keyboard = seat
                .get_keyboard()
                .expect("keyboard disappeared between input handoff validation and focus transfer");
            if keyboard.current_focus().as_ref().is_some_and(same) {
                keyboard.set_focus(&mut self.state, None, SERIAL_COUNTER.next_serial());
            }
            self.state.clear_pointer(seat, &client, time);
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
                    project,
                },
            );
        }
        if focus.is_some() {
            self.keyboard
                .set_focus(&mut self.state, focus, SERIAL_COUNTER.next_serial());
        }
        Ok(Some(old))
    }

    pub fn release_routes(&mut self, change: RouteChange) {
        if !matches!(change, RouteChange::Viewport)
            && let Some(server) = &mut self.state.x11
        {
            server.release_selection(
                &self.inputs[self.selected],
                matches!(change, RouteChange::ReturnSeat),
                &self.state.display,
            );
        }
        if matches!(change, RouteChange::ReturnSeat) {
            self.keyboard.set_modifier_state(ModifiersState::default());
        }
        let released: Vec<_> = self
            .state
            .routes
            .iter()
            .filter(|(_, r)| r.source == self.inputs[self.selected])
            .filter(|(_, r)| match r.role() {
                Some(SeatRole::Layer(_)) => true,
                Some(SeatRole::InputMethod) => matches!(change, RouteChange::ReturnSeat),
                None => !matches!(change, RouteChange::Viewport),
            })
            .map(|(id, _)| id.clone())
            .collect();
        for client in released {
            if self.state.routes[&client].role().is_some() {
                self.disconnect(client, super::DisconnectReason::ConnectionClosed);
            } else {
                self.state.end_route(&client);
            }
        }
    }

    pub(super) fn refresh_route(&mut self, id: &ClientId) {
        let Some(route) = self.state.routes.get(id) else {
            return;
        };
        // Releasing devices can end a click route, never a private binding.
        if route.role().is_none()
            && self
                .shared_input(&route.client)
                .is_none_or(|(i, kind)| self.inputs[i] != route.wire || kind != route.project)
        {
            self.state.end_route(id);
        }
    }
}

impl ProtocolState {
    fn clear_pointer(&mut self, seat: &Input, client: &Client, time: u32) {
        let pointer = seat
            .get_pointer()
            .expect("clearing client pointer focus requires a seat pointer");
        if pointer.current_focus().and_then(|t| t.0.client()).as_ref() == Some(client) {
            let event = MotionEvent {
                location: pointer.current_location(),
                serial: SERIAL_COUNTER.next_serial(),
                time,
            };
            pointer.motion(self, None, &event);
            pointer.frame(self);
        }
    }

    fn end_route(&mut self, id: &ClientId) {
        let route = self.routes[id].clone();
        let belongs = |target: &Target| target.0.client().as_ref() == Some(&route.client);
        if route.project != Project::Pointer
            && let Some(target) = route
                .source
                .get_keyboard()
                .expect("input route ended without its source keyboard")
                .current_focus()
                .filter(belongs)
        {
            if route.projects(Project::Keyboard) {
                target.keyboard_leave(&route.wire, &route.client, SERIAL_COUNTER.next_serial());
            }
            // Preserve the logical keyboard focus for a late native binding.
            self.switch_text_input(&route.source, &target.0);
        }
        let time = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .as_millis();
        self.clear_pointer(&route.source, &route.client, time);
        // A muted focus never received enter. Discard it before allowing
        // native keys, so the next focus change starts a fresh stream.
        let keyboard = route
            .wire
            .get_keyboard()
            .expect("input route ended without its wire keyboard");
        if keyboard.current_focus().as_ref().is_some_and(belongs) {
            keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        }
        self.routes.remove(id);
    }
}

impl Route {
    pub(super) fn projects(&self, device: Project) -> bool {
        self.source != self.wire
            && (self.project == Project::Both
                || self.project == device
                || (self.project == Project::Keyboard && device == Project::Text))
    }

    fn role(&self) -> Option<&SeatRole> {
        ClientState::get(&self.client)
            .expect("input route refers to a client without protocol state")
            .binding
            .as_ref()
            .map(|owner| &owner.role)
    }

    fn keyboard_enter(&self) {
        let keyboard = self
            .source
            .get_keyboard()
            .expect("late keyboard binding has no source keyboard to read focus from");
        let Some(target) = keyboard
            .current_focus()
            .filter(|t| t.0.client().as_ref() == Some(&self.client))
        else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        let keys = keyboard
            .pressed_keys()
            .into_iter()
            .flat_map(|k| (k.raw() - 8).to_ne_bytes())
            .collect::<Vec<_>>();
        let mods = keyboard.modifier_state().serialized;
        let wire = self
            .wire
            .get_keyboard()
            .expect("late keyboard binding has no wire keyboard to receive focus");
        if let Some(kbd) = wire.client_keyboards(&self.client).last() {
            kbd.enter(serial.into(), &target.0, keys.clone());
            kbd.modifiers(
                serial.into(),
                mods.depressed,
                mods.latched,
                mods.locked,
                mods.layout_effective,
            );
        };
    }

    pub(super) fn pointer_focus<'a>(
        &self,
        state: &'a ProtocolState,
    ) -> Option<&'a super::warp::Enter> {
        state.pointer_enters.get(&self.source).filter(|enter| {
            enter.surface.is_alive() && enter.surface.client().as_ref() == Some(&self.client)
        })
    }

    fn pointer_enter(&self, state: &ProtocolState) {
        let Some(focus) = self.pointer_focus(state) else {
            return;
        };
        if let Some(ptr) = focus.wire.client_pointers(&self.client).last() {
            focus.send_enter(&self.client, &ptr);
            if ptr.version() >= 5 {
                ptr.frame();
            }
        };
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
            .expect("projected keyboard leave has no destination keyboard")
            .client_keyboards(client)
        {
            kbd.leave(serial.into(), &self.0);
        }
    }

    fn pointer_leave(&self, wire: &Input, client: &Client, serial: Serial) {
        for ptr in wire
            .get_pointer()
            .expect("projected pointer leave has no destination pointer")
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
        state.text.keyboard_change(seat);
        let text = state
            .text_destination(&self.0, seat)
            .expect("keyboard focus and text input disagree on the owning seat");
        state.text.enter(seat, &text, &self.0);
        // Keep text-input focus on the source. Entering the wire Seat's
        // keyboard here would deactivate an unrelated IME (possibly the lock screen).
        if wire != *seat
            && let Some(client) = self.0.client()
        {
            for kbd in wire
                .get_keyboard()
                .expect("projected keyboard enter has no destination keyboard")
                .client_keyboards(&client)
            {
                let pressed = keys
                    .iter()
                    .flat_map(|k| (k.raw_code().raw() - 8).to_ne_bytes())
                    .collect();
                kbd.enter(serial.into(), &self.0, pressed);
            }
        }
        if let Some(x) = state.xwindow(&self.0).cloned() {
            KeyboardTarget::enter(x.as_ref(), seat, state, keys, serial);
            // XWM requests and wl_pointer events use different sockets. Xwayland
            // must process the raise and focus before it hit-tests the first
            // click. Smithay exposes an XRes round trip on this connection,
            // but no standalone sync. Only pay for it on X11 focus changes.
            if let Err(error) = x.get_client_pid() {
                eprintln!("axial: synchronizing X11 focus: {error}");
            }
        } else {
            KeyboardTarget::enter(&self.0, seat, state, keys, serial);
        }
    }

    fn leave(&self, seat: &Input, state: &mut ProtocolState, serial: Serial) {
        state.leave_text(seat);
        let Some(wire) = state.destination(&self.0, seat) else {
            return;
        };
        state.text.keyboard_change(seat);
        if wire != *seat
            && let Some(client) = self.0.client()
        {
            self.keyboard_leave(&wire, &client, serial);
        }
        if let Some(enter) = state.pointer_enters.get(seat).cloned() {
            enter.release_constraint(state);
        }
        if let Some(x) = state.xwindow(&self.0).cloned() {
            KeyboardTarget::leave(x.as_ref(), seat, state, serial);
        } else {
            KeyboardTarget::leave(&self.0, seat, state, serial);
        }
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
            // A toolkit can process the copy shortcut after receiving key-up.
            if value == KeyState::Released
                && let Some(press) = state.last_press.get_mut(seat)
                && press.focus == self.0
            {
                press.key_release = Some(serial);
            }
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
            if let Some(wire) = state.resolve(&self.0,seat,Project::Pointer) {
                PointerTarget::$event(&self.0, &wire, state, $($arg),*);
            }
        }
    )*};
}

impl PointerTarget<ProtocolState> for Target {
    fn enter(&self, seat: &Input, state: &mut ProtocolState, event: &MotionEvent) {
        let Some(wire) = state.resolve(&self.0, seat, Project::Pointer) else {
            return;
        };
        state.pointer_enters.insert(
            seat.clone(),
            super::warp::Enter {
                wire: wire
                    .get_pointer()
                    .expect("pointer enter resolved to a wire seat without a pointer"),
                serial: event.serial,
                local: event.location,
                surface: self.0.clone(),
                pending: None,
            },
        );
        if wire == *seat {
            PointerTarget::enter(&self.0, seat, state, event);
        } else if let Some(client) = self.0.client() {
            // Preserve the wire Seat's cursor serial and focus.
            let focus = &state.pointer_enters[seat];
            for ptr in focus.wire.client_pointers(&client) {
                focus.send_enter(&client, &ptr);
            }
        }
    }

    fn leave(&self, seat: &Input, state: &mut ProtocolState, serial: Serial, time: u32) {
        let Some(wire) = state.resolve(&self.0, seat, Project::Pointer) else {
            return;
        };
        let enter = state.pointer_enters.remove(seat);
        // Smithay 0.7 deactivates even a pending constraint on leave, which
        // would consume a one-shot lock before the first relative motion.
        if wire == *seat && !enter.as_ref().is_some_and(|e| e.constraint_pending()) {
            PointerTarget::leave(&self.0, seat, state, serial, time);
        } else if let Some(client) = self.0.client() {
            if let Some(enter) = enter {
                enter.release_constraint(state);
            }
            super::gestures::cancel(state, &self.0, &wire, serial, time);
            self.pointer_leave(&wire, &client, serial);
        }
    }

    fn motion(&self, seat: &Input, state: &mut ProtocolState, event: &MotionEvent) {
        if let Some(wire) = state.resolve(&self.0, seat, Project::Pointer) {
            if let Some(enter) = state.pointer_enters.get_mut(seat) {
                enter.local = event.location;
            }
            PointerTarget::motion(&self.0, &wire, state, event);
        }
    }

    forward_pointer! {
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

use smithay::{
    input::dnd::{DndFocus, Source},
    utils::{Logical, Point},
};

impl DndFocus<ProtocolState> for Target {
    type OfferData<S: Source> = <WlSurface as DndFocus<ProtocolState>>::OfferData<S>;

    fn enter<S: Source>(
        &self,
        state: &mut ProtocolState,
        display: &DisplayHandle,
        source: Arc<S>,
        seat: &Input,
        location: Point<f64, Logical>,
        serial: &Serial,
    ) -> Option<Self::OfferData<S>> {
        let wire = state.resolve(&self.0, seat, Project::Pointer)?;
        DndFocus::enter(&self.0, state, display, source, &wire, location, serial)
    }
    fn motion<S: Source>(
        &self,
        state: &mut ProtocolState,
        offer: Option<&mut Self::OfferData<S>>,
        seat: &Input,
        location: Point<f64, Logical>,
        time: u32,
    ) {
        if let Some(wire) = state.resolve(&self.0, seat, Project::Pointer) {
            DndFocus::motion::<S>(&self.0, state, offer, &wire, location, time)
        }
    }
    fn leave<S: Source>(
        &self,
        state: &mut ProtocolState,
        offer: Option<&mut Self::OfferData<S>>,
        seat: &Input,
    ) {
        if let Some(wire) = state.resolve(&self.0, seat, Project::Pointer) {
            DndFocus::leave::<S>(&self.0, state, offer, &wire)
        }
    }
    fn drop<S: Source>(
        &self,
        state: &mut ProtocolState,
        offer: Option<&mut Self::OfferData<S>>,
        seat: &Input,
    ) {
        if let Some(wire) = state.resolve(&self.0, seat, Project::Pointer) {
            DndFocus::drop::<S>(&self.0, state, offer, &wire)
        }
    }
}
