use std::{io, os::fd::OwnedFd, os::unix::net::UnixStream, sync::Arc};

use smithay::{
    delegate_input_method_manager, delegate_text_input_manager, delegate_virtual_keyboard_manager,
    desktop::{PopupKind, PopupManager, find_popup_root_surface},
    reexports::wayland_server::{Client, protocol::wl_surface::WlSurface},
    utils::{Logical, Rectangle},
    wayland::{
        compositor::with_states,
        input_method::{
            InputMethodHandler, InputMethodKeyboardGrab, InputMethodManagerState, PopupSurface,
        },
        shell::xdg::SurfaceCachedState,
        text_input::TextInputManagerState,
        virtual_keyboard::VirtualKeyboardManagerState,
    },
};

use super::{ClientState, ProtocolState, WaylandControl, WlEvent};

delegate_text_input_manager!(ProtocolState);
delegate_input_method_manager!(ProtocolState);
delegate_virtual_keyboard_manager!(ProtocolState);

impl WaylandControl {
    /// Only the peer of this socket may intercept physical input or send virtual keys.
    /// Applications on the listening socket only see text-input-v3.
    pub fn input_method_socket(&mut self) -> io::Result<OwnedFd> {
        let (server, peer) = UnixStream::pair()?;
        let display = &mut self.state.display;
        let trusted = display
            .insert_client(server, Arc::new(ClientState::default()))?
            .id();
        self.clients.push_back(trusted.clone());
        let is_ime = move |client: &Client| client.id() == trusted;
        InputMethodManagerState::new::<ProtocolState, _>(display, is_ime.clone());
        VirtualKeyboardManagerState::new::<ProtocolState, _>(display, is_ime);
        TextInputManagerState::new::<ProtocolState>(display);
        Ok(peer.into())
    }

    // The input method follows the application focus. It must not trap the
    // compositor's shortcuts or prevent clicks from moving focus.
    pub fn keyboard_is_grabbed(&self) -> bool {
        self.keyboard
            .with_grab(|_, grab| !grab.is::<InputMethodKeyboardGrab>())
            .unwrap_or(false)
    }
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
