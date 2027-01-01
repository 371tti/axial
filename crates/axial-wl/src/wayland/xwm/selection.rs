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

const UTF8: &str = "text/plain;charset=utf-8";
const PLAIN: &str = "text/plain";

#[derive(Clone, Copy)]
pub(in crate::wayland) enum Announce {
    All,
    #[cfg(axial_smithay)]
    FocusOnly,
    DataControlOnly,
}

fn plain_text(types: &[String]) -> bool {
    let (mut utf8, mut plain) = (false, false);
    for mime in types {
        match mime.as_str() {
            UTF8 => utf8 = true,
            PLAIN => plain = true,
            "MULTIPLE" | "SAVE_TARGETS" | "STRING" | "COMPOUND_TEXT" => (),
            _ => return false,
        }
    }
    utf8 && plain
}

// XFixes and TARGETS may both arrive after focus leaves X11. Use the X
// server's order for ownership changes. A newer local copy resets both.
#[derive(Default)]
struct Incoming {
    #[cfg(axial_smithay)]
    accepted: std::ops::Range<u64>,
    pending: bool,
}

#[derive(Default)]
pub(super) struct Selections {
    owner: Option<Input>,
    focused: bool,
    incoming: [Incoming; 2],
    // Smithay reports MIME types on changes, but a Seat can focus X11 later.
    offers: HashMap<Input, [Option<Vec<String>>; 2]>,
    serial: u64,
}

fn current(seat: &Input, target: SelectionTarget) -> Option<u64> {
    match target {
        Clipboard => current_data_device_selection_userdata(seat),
        Primary => current_primary_selection_userdata(seat),
    }
    .map(|value| value.0)
}

impl Server {
    #[cfg(axial_smithay)]
    fn mark_selection_focus(&mut self, targets: &[SelectionTarget]) {
        let wm = self
            .wm
            .as_ref()
            .expect("X11 focus requires a window manager");
        let sequence = match wm.selection_boundary() {
            Ok(sequence) => sequence,
            Err(error) => {
                eprintln!("axial: X11 selection boundary: {error}");
                self.selections.incoming = Default::default();
                self.stopped = true;
                return;
            }
        };
        for &target in targets {
            let interval = &mut self.selections.incoming[target as usize].accepted;
            if self.selections.focused {
                *interval = sequence..u64::MAX;
            } else {
                interval.end = sequence;
            }
        }
    }

    fn next_offer(&mut self, seat: &Input, target: SelectionTarget) -> u64 {
        if let Some(offers) = self.selections.offers.get_mut(seat) {
            offers[target as usize] = None;
        }
        self.selections.serial += 1;
        self.selections.serial
    }

    // XConvertSelection can request text without first asking for TARGETS.
    // Only expose this path if focus actually leaves X11 during the query.
    #[cfg(axial_smithay)]
    fn offer_pending_text(&mut self, display: &DisplayHandle, seat: &Input) {
        if !self.selections.focused
            && self.selections.incoming[Clipboard as usize].pending
            && current(seat, Clipboard).is_none()
        {
            let serial = self.next_offer(seat, Clipboard);
            set_data_device_selection(
                display,
                seat,
                vec![UTF8.into(), PLAIN.into()],
                (serial, Announce::FocusOnly),
            );
        }
    }

    fn publish(&mut self, seat: &Input, target: SelectionTarget) {
        if let Some(wm) = &mut self.wm
            && !self.selections.incoming[target as usize].pending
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

    pub(super) fn clear_offer(&mut self, display: &DisplayHandle, target: SelectionTarget) {
        self.selections.incoming[target as usize].pending = false;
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
        self.selections.incoming = Default::default();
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
        if self.selections.focused == focused {
            return;
        }
        self.selections.focused = focused;
        if focused {
            for target in [Clipboard, Primary] {
                self.publish(seat, target);
            }
        }
        #[cfg(axial_smithay)]
        {
            self.mark_selection_focus(&[Clipboard, Primary]);
            self.offer_pending_text(display, seat);
        }
    }
}

impl SelectionHandler for ProtocolState {
    // A request for an obsolete offer must never read a replacement's contents.
    type SelectionUserData = (u64, Announce);

    #[cfg(axial_smithay)]
    fn announce_clipboard((_, notice): &Self::SelectionUserData, control: bool) -> bool {
        match notice {
            Announce::All => true,
            Announce::FocusOnly => !control,
            Announce::DataControlOnly => control,
        }
    }

    fn new_selection(
        &mut self,
        target: SelectionTarget,
        source: Option<SelectionSource>,
        seat: Input,
    ) {
        let Some(server) = &mut self.x11 else { return };
        let types = source.map(|s| s.mime_types());
        server.selections.offers.entry(seat.clone()).or_default()[target as usize] = types.clone();
        if server.selections.owner.as_ref() == Some(&seat) {
            server.selections.incoming[target as usize] = Incoming::default();
            if server.selections.focused
                && let Some(wm) = &mut server.wm
            {
                report(wm.new_selection(target, types));
                #[cfg(axial_smithay)]
                server.mark_selection_focus(&[target]);
            }
        }
    }
    fn send_selection(
        &mut self,
        target: SelectionTarget,
        mime: String,
        fd: OwnedFd,
        seat: Input,
        (serial, _): &Self::SelectionUserData,
    ) {
        if self.selection_owner() == Some(&seat)
            && current(&seat, target) == Some(*serial)
            && let Some(wm) = self.x11.as_mut().and_then(|server| server.wm.as_mut())
        {
            report(wm.send_selection(target, mime, fd));
        }
    }
}

impl ProtocolState {
    fn selection_owner(&self) -> Option<&Input> {
        let seat = self.x11.as_ref()?.selections.owner.as_ref()?;
        (self.lock.is_none() || self.independent_seats.contains(seat)).then_some(seat)
    }

    pub(super) fn x11_seat(&self) -> Option<&Input> {
        let focused = self.x11.as_ref()?.selections.focused;
        self.selection_owner().filter(|_| focused)
    }

    #[cfg(axial_smithay)]
    pub(super) fn pending_x11_selection(&mut self, target: SelectionTarget, sequence: u64) {
        let seat = self.selection_owner().cloned();
        if let Some(server) = &mut self.x11 {
            server.clear_offer(&self.display, target);
            let incoming = &mut server.selections.incoming[target as usize];
            let Some(seat) = seat else { return };
            incoming.pending = incoming.accepted.contains(&sequence);
            if target == Clipboard {
                server.offer_pending_text(&self.display, &seat);
            }
        }
    }

    pub(super) fn receive_x11_selection(&mut self, target: SelectionTarget, types: Vec<String>) {
        let Some(seat) = self.selection_owner().cloned() else {
            return;
        };
        let server = self
            .x11
            .as_mut()
            .expect("X11 selection owner outlived its Xwayland server");
        #[cfg(axial_smithay)]
        let allowed = std::mem::take(&mut server.selections.incoming[target as usize].pending);
        #[cfg(not(axial_smithay))]
        let allowed = server.selections.focused;
        if !allowed {
            return;
        }
        // GTK cancels a pending read when its offer is replaced. If TARGETS
        // adds only legacy X11 text aliases, keep the offer until focus changes.
        let notice = if cfg!(axial_smithay)
            && target == Clipboard
            && let Some(serial) = current(&seat, target)
            && plain_text(&types)
        {
            (serial, Announce::DataControlOnly)
        } else {
            (server.next_offer(&seat, target), Announce::All)
        };
        match target {
            Clipboard => set_data_device_selection(&self.display, &seat, types, notice),
            Primary => set_primary_selection(&self.display, &seat, types, notice),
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
