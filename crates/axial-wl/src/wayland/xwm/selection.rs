//! X11 has one selection of each kind. Wayland owns one pair per Seat.
use super::{ProtocolState, Server, report};
use smithay::{
    input::Seat,
    reexports::wayland_server::DisplayHandle,
    wayland::selection::{
        SelectionHandler, SelectionSource,
        SelectionTarget::{self, Clipboard, Primary},
        data_device::{
            clear_data_device_selection, current_data_device_selection_userdata,
            request_data_device_client_selection, set_data_device_selection,
        },
        primary_selection::{
            clear_primary_selection, current_primary_selection_userdata,
            request_primary_client_selection, set_primary_selection,
        },
    },
};
use std::{collections::HashMap, os::fd::OwnedFd};
type Input = Seat<ProtocolState>;

#[derive(Default)]
pub(super) struct Selections {
    owner: Option<Input>,
    focused: bool,
    // Smithay reports MIME types on changes, but a Seat can focus X11 later.
    offers: HashMap<Input, [Option<Vec<String>>; 2]>,
    serial: u64,
}

fn current(seat: &Input, target: SelectionTarget) -> Option<u64> {
    match target {
        Clipboard => current_data_device_selection_userdata(seat),
        Primary => current_primary_selection_userdata(seat),
    }
    .map(|value| *value)
}

impl Server {
    fn publish(&mut self, seat: &Input, target: SelectionTarget) {
        if let Some(wm) = &mut self.wm
            && current(seat, target).is_none()
        {
            report(
                wm.new_selection(
                    target,
                    self.selections
                        .offers
                        .get(seat)
                        .and_then(|v| v[target as usize].clone()),
                ),
            );
        }
    }

    pub(super) fn clear_offer(&self, display: &DisplayHandle, target: SelectionTarget) {
        if let Some(seat) = &self.selections.owner
            && current(seat, target).is_some()
        {
            match target {
                Clipboard => clear_data_device_selection(display, seat),
                Primary => clear_primary_selection(display, seat),
            }
        }
    }

    pub(super) fn withdraw(&mut self, display: &DisplayHandle) {
        for target in [Clipboard, Primary] {
            self.clear_offer(display, target);
            if let Some(wm) = &mut self.wm {
                report(wm.new_selection(target, None));
            }
        }
        self.selections.owner = None;
        self.selections.focused = false;
    }

    pub(in crate::wayland) fn release_selection(
        &mut self,
        seat: &Input,
        returned: bool,
        display: &DisplayHandle,
    ) {
        if self.selections.owner.as_ref() == Some(seat) {
            self.withdraw(display);
        }
        if returned {
            self.selections.offers.remove(seat);
        }
    }

    pub(in crate::wayland) fn focus_selection(
        &mut self,
        seat: &Input,
        focused: bool,
        display: &DisplayHandle,
    ) {
        if self.selections.owner.as_ref() != Some(seat) {
            if !focused {
                return;
            }
            if self.selections.owner.is_some() {
                self.withdraw(display);
            }
            self.selections.owner = Some(seat.clone());
        }
        self.selections.focused = focused;
        if focused {
            for target in [Clipboard, Primary] {
                self.publish(seat, target);
            }
        }
    }
}

impl SelectionHandler for ProtocolState {
    // A request for an obsolete offer must never read a replacement's contents.
    type SelectionUserData = u64;
    fn new_selection(
        &mut self,
        target: SelectionTarget,
        source: Option<SelectionSource>,
        seat: Input,
    ) {
        let Some(server) = &mut self.x11 else { return };
        let types = source.map(|s| s.mime_types());
        server.selections.offers.entry(seat.clone()).or_default()[target as usize] = types.clone();
        if server.selections.focused
            && server.selections.owner.as_ref() == Some(&seat)
            && let Some(wm) = &mut server.wm
        {
            report(wm.new_selection(target, types));
        }
    }
    fn send_selection(
        &mut self,
        target: SelectionTarget,
        mime: String,
        fd: OwnedFd,
        seat: Input,
        serial: &u64,
    ) {
        if let Some(server) = &mut self.x11
            && server.selections.owner.as_ref() == Some(&seat)
            && current(&seat, target) == Some(*serial)
            && (self.lock.is_none() || self.independent_seats.contains(&seat))
            && let Some(wm) = &mut server.wm
        {
            report(wm.send_selection(target, mime, fd));
        }
    }
}

impl ProtocolState {
    pub(super) fn x11_seat(&self) -> Option<&Input> {
        let selections = &self.x11.as_ref()?.selections;
        let seat = selections.owner.as_ref()?;
        (selections.focused && (self.lock.is_none() || self.independent_seats.contains(seat)))
            .then_some(seat)
    }

    pub(super) fn receive_x11_selection(&mut self, target: SelectionTarget, types: Vec<String>) {
        let Some(seat) = self.x11_seat().cloned() else {
            return;
        };
        let server = self.x11.as_mut().expect("active X11 Seat");
        server.selections.offers.entry(seat.clone()).or_default()[target as usize] = None;
        server.selections.serial += 1;
        let serial = server.selections.serial;
        match target {
            Clipboard => set_data_device_selection(&self.display, &seat, types, serial),
            Primary => set_primary_selection(&self.display, &seat, types, serial),
        }
    }

    pub(super) fn send_to_x11(&self, target: SelectionTarget, mime: String, fd: OwnedFd) {
        if let Some(seat) = self.x11_seat() {
            match target {
                Clipboard => report(request_data_device_client_selection(seat, mime, fd)),
                Primary => report(request_primary_client_selection(seat, mime, fd)),
            }
        }
    }
}
