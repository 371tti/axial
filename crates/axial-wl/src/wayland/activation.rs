use super::{ClientId, ProtocolState, Serial, WlEvent};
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
    pub button_release: Option<Serial>,
    pub key_release: Option<Serial>,
    pub focus: WlSurface,
    pub at: Instant,
    pub issued: bool,
}

impl Press {
    pub(super) fn current_for(&self, client: &ClientId) -> bool {
        self.at.elapsed() <= LIFETIME && self.focus.client().is_some_and(|c| &c.id() == client)
    }

    pub(super) fn matches(&self, serial: Serial) -> bool {
        self.serial == serial || self.button_release == Some(serial)
    }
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
                .expect("shell activation cannot inspect pointer bindings without a pointer")
                .client_pointers(client)
                .next()
                .is_some()
        };
        if has_pointer(&seat)
            || seat
                .get_keyboard()
                .expect("shell activation cannot inspect keyboard bindings without a keyboard")
                .client_keyboards(client)
                .next()
                .is_some()
        {
            return seat;
        }
        let mut clicks = self.last_press.iter_mut().filter(|(source, press)| {
            press.button_release.is_some()
                && !press.issued
                && press.current_for(&client.id())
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
            || !press.matches(serial)
            || !press.current_for(client)
            || data
                .surface
                .is_some_and(|s| s.client() != press.focus.client())
        {
            return false;
        }
        press.issued = true;
        self.launch_hints.remove(&seat);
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
            self.launch_hints.remove(seat);
            // XDG activation is already satisfied on this Seat. Only explicit
            // navigation (taskbar or WMC) should reveal a focused window.
            if seat
                .get_keyboard()
                .expect("activation token refers to a seat without a keyboard")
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

impl super::WaylandControl {
    pub fn launch_token(&mut self) -> String {
        let activation = &mut self.state.activation;
        activation.retain_tokens(|_, t| t.timestamp.elapsed() <= LIFETIME);
        let (token, data) = activation.create_external_token(None);
        data.user_data
            .insert_if_missing(|| self.inputs[self.selected].clone());
        token.as_str().to_owned()
    }

    /// An application may open another window or spawn a client without
    /// passing an activation token. Only consider input sent to that process.
    pub fn recent_input_seat(&self, pid: u32) -> Option<usize> {
        self.state
            .last_input
            .iter()
            .filter(|(_, (focus, at))| {
                at.elapsed() <= LIFETIME
                    && match self.state.xwindow(focus) {
                        Some(x) => super::xwm::client_pid(x) == Some(pid),
                        None => focus
                            .client()
                            .and_then(|c| c.get_credentials(&self.state.display).ok())
                            .is_some_and(|c| c.pid as u32 == pid),
                    }
            })
            .max_by_key(|(_, (_, at))| *at)
            .and_then(|(seat, _)| self.inputs.iter().position(|s| s == seat))
    }

    pub fn note_launch(&mut self) {
        self.state
            .launch_hints
            .insert(self.inputs[self.selected].clone(), Instant::now());
    }

    /// PID ancestry can vanish before a detached launcher maps its window.
    /// A shortcut or trusted shell press is a one-shot hint, never a serial.
    pub fn launch_seat(&mut self, known: Option<usize>) -> Option<usize> {
        if let Some(index) = known {
            self.state.launch_hints.remove(&self.inputs[index]);
            return Some(index);
        }
        let mut candidates = self
            .state
            .launch_hints
            .drain()
            .filter(|(_, at)| at.elapsed() <= LIFETIME);
        let (seat, _) = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        self.inputs.iter().position(|s| *s == seat)
    }

    pub fn reset_activation(&mut self) {
        let seat = &self.inputs[self.selected];
        self.state.last_press.remove(seat);
        self.state.last_input.remove(seat);
        self.state.launch_hints.remove(seat);
        self.state
            .activation
            .retain_tokens(|_, data| data.user_data.get::<Seat<ProtocolState>>() != Some(seat));
    }
}
