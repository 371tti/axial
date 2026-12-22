use std::{io, os::fd::OwnedFd};

use smithay::{
    desktop::{PopupKind, PopupManager, find_popup_root_surface},
    reexports::{
        wayland_protocols_misc::zwp_virtual_keyboard_v1::server::{
            zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as Manager,
            zwp_virtual_keyboard_v1::{self as vk, ZwpVirtualKeyboardV1 as VirtualKeyboard},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, Resource, delegate_dispatch,
            delegate_global_dispatch, protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Rectangle},
    wayland::{
        compositor::with_states,
        input_method::{
            InputMethodHandler, InputMethodKeyboardGrab, InputMethodManagerState, PopupSurface,
        },
        shell::xdg::SurfaceCachedState,
        virtual_keyboard::{
            VirtualKeyboardManagerGlobalData, VirtualKeyboardManagerState, VirtualKeyboardUserData,
        },
    },
};

use super::{
    CaptureSource, ClientState, ProtocolState, WaylandControl, WlEvent, routing::SeatRole,
};

delegate_global_dispatch!(ProtocolState: [Manager: VirtualKeyboardManagerGlobalData] => VirtualKeyboardManagerState);
delegate_dispatch!(ProtocolState: [Manager: ()] => VirtualKeyboardManagerState);

pub(super) fn register(display: &DisplayHandle) {
    let trusted = |client: &Client| {
        client
            .get_data::<ClientState>()
            .and_then(|s| s.binding.as_ref())
            .is_some_and(|owner| matches!(owner.role, SeatRole::InputMethod))
    };
    InputMethodManagerState::new::<ProtocolState, _>(display, trusted);
    VirtualKeyboardManagerState::new::<ProtocolState, _>(display, trusted);
}

impl Dispatch<VirtualKeyboard, VirtualKeyboardUserData<Self>> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        keyboard: &VirtualKeyboard,
        req: vk::Request,
        data: &VirtualKeyboardUserData<Self>,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if !matches!(req, vk::Request::Keymap { .. } | vk::Request::Destroy) {
            let source = &state.routes[&client.id()].source;
            if state.lock.is_some() && !state.independent_seats.contains(source) {
                return;
            }
            if let vk::Request::Key {
                time,
                key,
                state: value,
            } = req
            {
                let Some(target) = source.get_keyboard().and_then(|k| k.current_focus()) else {
                    return;
                };
                let Some(wire) = state.destination(&target.0, source) else {
                    return;
                };
                // Smithay sends virtual keys directly to the source wl_keyboards,
                // bypassing KeyboardTarget::key. A single-seat client has none there.
                if wire != *source {
                    use smithay::{
                        reexports::wayland_server::protocol::wl_keyboard::KeyState,
                        utils::SERIAL_COUNTER,
                    };
                    if let Some(client) = target.0.client() {
                        let serial = SERIAL_COUNTER.next_serial();
                        let key_state = if value == 1 {
                            KeyState::Pressed
                        } else {
                            KeyState::Released
                        };
                        for kbd in wire
                            .get_keyboard()
                            .expect("seat provides a keyboard")
                            .client_keyboards(&client)
                        {
                            kbd.key(serial.into(), time, key, key_state);
                        }
                    }
                    return;
                }
            }
        }
        <VirtualKeyboardManagerState as Dispatch<_, _, Self>>::request(
            state, client, keyboard, req, data, display, init,
        );
    }
}

impl WaylandControl {
    pub fn independent_seat(&self, index: usize) -> bool {
        self.state.independent_seats.contains(&self.inputs[index])
    }

    pub fn set_seat_source(&mut self, index: usize, source: Option<CaptureSource>) {
        let seat = &self.inputs[index];
        if matches!(source, Some(CaptureSource::Virtual(_))) {
            self.state.independent_seats.insert(seat.clone());
        } else {
            self.state.independent_seats.remove(seat);
        }
    }

    /// Only the peer of this socket may intercept physical input or send virtual keys.
    /// Applications on the listening socket only see text-input-v3.
    pub fn input_method_socket(&mut self, index: usize) -> io::Result<OwnedFd> {
        let socket = self.owned_socket(index, SeatRole::InputMethod)?;
        self.state.text.with_ime = true;
        Ok(socket)
    }

    // The input method follows the application focus. It must not trap the
    // compositor's shortcuts or prevent clicks from moving focus.
    pub fn any_keyboard_grab(&self) -> bool {
        self.keyboard.is_grabbed()
    }
    pub fn keyboard_is_grabbed(&self) -> bool {
        blocks_focus(&self.keyboard)
    }
}

pub(super) fn blocks_focus(keyboard: &super::KeyboardHandle<ProtocolState>) -> bool {
    keyboard
        .with_grab(|_, grab| !grab.is::<InputMethodKeyboardGrab>())
        .unwrap_or(false)
}

impl InputMethodHandler for ProtocolState {
    fn new_popup(&mut self, popup: PopupSurface) {
        self.popup_repositioned(popup.clone());
        if self.popups.track_popup(popup.into()).is_err() {
            eprintln!("axial: input method popup has no live parent");
        }
    }

    fn dismiss_popup(&mut self, popup: PopupSurface) {
        let popup = PopupKind::InputMethod(popup);
        if let Ok(root) = find_popup_root_surface(&popup)
            && PopupManager::dismiss_popup(&root, &popup).is_ok()
        {
            self.events.push_back(WlEvent::TreeChanged);
        }
    }

    fn popup_repositioned(&mut self, popup: PopupSurface) {
        // Leave the parent offset to PopupManager. The renderer knows the
        // actual popup extent, viewport scale and available screen space.
        popup.set_location((0, 0).into());
        self.events.push_back(WlEvent::TreeChanged);
    }

    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, Logical> {
        with_states(parent, |states| {
            states
                .cached_state
                .get::<SurfaceCachedState>()
                .current()
                .geometry
                .unwrap_or_default()
        })
    }
}
