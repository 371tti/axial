//! KDE keystate has no Seat argument. Only the launched shell sees the primary seat's LEDs.
use super::{ProtocolState, is_shell};
use smithay::{
    input::keyboard::LedState,
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, backend::ClientId,
    },
};
use wayland_protocols_plasma::keystate::server::org_kde_kwin_keystate::{
    Key, OrgKdeKwinKeystate as Listener, Request, State,
};

#[derive(Default)]
pub(super) struct Keys {
    leds: LedState,
    listeners: Vec<Listener>,
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Listener, _>(4, ());
}

fn report(listener: &Listener, leds: LedState) {
    for (key, lit) in [
        (Key::Capslock, leds.caps),
        (Key::Numlock, leds.num),
        (Key::Scrolllock, leds.scroll),
    ] {
        let state = if lit == Some(true) {
            State::Locked
        } else {
            State::Unlocked
        };
        listener.stateChanged(key as u32, state as u32);
    }
}

impl Keys {
    pub(super) fn changed(&mut self, leds: LedState) {
        self.leds = leds;
        for listener in &self.listeners {
            report(listener, leds);
        }
    }
}

impl GlobalDispatch<Listener, ()> for ProtocolState {
    fn can_view(client: Client, _: &()) -> bool {
        is_shell(&client)
    }
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Listener>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        state.keys.listeners.push(init.init(id, ()));
    }
}

impl Dispatch<Listener, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        listener: &Listener,
        req: Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let Request::FetchStates = req {
            report(listener, state.keys.leds);
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, object: &Listener, _: &()) {
        state.keys.listeners.retain(|listener| listener != object);
    }
}
