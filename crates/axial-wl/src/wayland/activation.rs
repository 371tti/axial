use super::{ProtocolState, Serial, WlEvent};
use smithay::{
    input::Seat,
    reexports::wayland_server::{Client, Resource, protocol::wl_surface::WlSurface},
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

impl ProtocolState {
    pub(super) fn shell_activation_seat(
        &mut self,
        client: &Client,
        seat: Seat<Self>,
    ) -> Seat<Self> {
        // Some shells bind every wl_seat, but request input devices on only one
        // and pass the last advertised seat to activate (which has no serial).
        let has_pointer = |s: &Seat<Self>| {
            s.get_pointer()
                .unwrap()
                .client_pointers(client)
                .next()
                .is_some()
        };
        if has_pointer(&seat)
            || seat
                .get_keyboard()
                .unwrap()
                .client_keyboards(client)
                .next()
                .is_some()
        {
            return seat;
        }
        let mut clicks = self.last_press.iter_mut().filter(|(source, press)| {
            press.release.is_some()
                && !press.issued
                && press.at.elapsed() <= LIFETIME
                && press.focus.client().as_ref() == Some(client)
                && self.layer_surfaces.contains_key(&press.focus)
                && has_pointer(source)
        });
        if let Some((source, press)) = clicks.next()
            && clicks.next().is_none()
        {
            press.issued = true;
            return source.clone();
        }
        seat
    }
}

impl XdgActivationHandler for ProtocolState {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.activation
    }

    fn token_created(&mut self, _: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let Some((serial, resource)) = data.serial else {
            return false;
        };
        let (Some(seat), Some(client)) = (Seat::from_resource(&resource), data.client_id.as_ref())
        else {
            return false;
        };
        let seat = self.input_seat(seat, client);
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
        // The token may be redeemed by another client after the next handoff.
        data.user_data.insert_if_missing(|| seat);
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
            && let Some(seat) = data.user_data.get::<Seat<Self>>()
        {
            // XDG activation is already satisfied on this Seat. Only explicit
            // navigation (taskbar or WMC) should recenter a focused window.
            if seat
                .get_keyboard()
                .unwrap()
                .current_focus()
                .is_some_and(|focus| focus.0 == surface)
            {
                return;
            }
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
        self.state
            .activation
            .retain_tokens(|_, data| data.user_data.get::<Seat<ProtocolState>>() != Some(seat));
    }
}
