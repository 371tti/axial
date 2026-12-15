use super::{ProtocolState, Serial, WlEvent};
use smithay::{
    input::Seat,
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    wayland::xdg_activation::{
        XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
    },
};
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(5);

pub(super) struct Press {
    pub serial: Serial,
    pub release: Option<Serial>,
    pub focus: WlSurface,
    pub at: Instant,
    pub issued: bool,
}

impl XdgActivationHandler for ProtocolState {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.activation
    }

    fn token_created(&mut self, _: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let Some((serial, resource)) = data.serial else {
            return false;
        };
        let Some(seat) = Seat::from_resource(&resource) else {
            return false;
        };
        let Some(press) = self.last_press.get_mut(&seat) else {
            return false;
        };
        if press.issued
            || press.at.elapsed() > LIFETIME
            || (serial != press.serial && Some(serial) != press.release)
            || !press
                .focus
                .client()
                .is_some_and(|client| Some(client.id()) == data.client_id)
            || data
                .surface
                .is_some_and(|s| s.client() != press.focus.client())
        {
            return false;
        }
        press.issued = true;
        self.activation
            .retain_tokens(|_, t| t.timestamp.elapsed() <= LIFETIME);
        true
    }

    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        self.activation.remove_token(&token);
        if data.timestamp.elapsed() <= LIFETIME
            && let Some((_, resource)) = data.serial
            && let Some(seat) = Seat::<Self>::from_resource(&resource)
        {
            self.events
                .push_back(WlEvent::ActivationRequested(seat.name().into(), surface));
        }
    }
}
smithay::delegate_xdg_activation!(ProtocolState);

impl super::WaylandControl {
    pub fn reset_activation(&mut self) {
        let seat = &self.inputs[self.selected];
        self.state.last_press.remove(seat);
        self.state.activation.retain_tokens(|_, data| {
            data.serial
                .as_ref()
                .and_then(|(_, resource)| Seat::from_resource(resource))
                .as_ref()
                .is_some_and(|source| source != seat)
        });
    }
}
