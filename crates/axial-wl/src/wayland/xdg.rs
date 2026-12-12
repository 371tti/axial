use std::error::Error;

use smithay::{
    delegate_xdg_shell,
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, find_popup_root_surface,
    },
    input::{
        Seat,
        pointer::{ClickGrab, Focus},
    },
    reexports::{
        wayland_protocols::xdg::shell::server::{xdg_toplevel, xdg_wm_base},
        wayland_server::{
            Resource,
            protocol::{wl_output, wl_seat, wl_surface::WlSurface},
        },
    },
    utils::{Clock, Monotonic, Rectangle, SERIAL_COUNTER, Serial},
    wayland::{
        compositor::{get_parent, get_role, with_states},
        shell::xdg::{
            Configure, PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface,
            XDG_POPUP_ROLE, XDG_TOPLEVEL_ROLE, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
    },
};

use super::{BufferUpdate, ProtocolState, ToplevelRequest, WaylandControl, WlEvent};

delegate_xdg_shell!(ProtocolState);

fn root_surface(mut surface: WlSurface) -> WlSurface {
    while let Some(parent) = get_parent(&surface) {
        surface = parent;
    }
    surface
}

impl ProtocolState {
    fn belongs_to(&self, focus: &WlSurface, root: &WlSurface) -> bool {
        let base = root_surface(focus.clone());
        base == *root
            || self
                .popups
                .find_popup(&base)
                .is_some_and(|popup| find_popup_root_surface(&popup).is_ok_and(|r| r == *root))
    }

    pub(super) fn cleanup_popups(&mut self) {
        self.popups.cleanup();
        let Some((seat, grab)) = &self.popup_grab else {
            return;
        };
        let pointer = seat.get_pointer().unwrap();
        if !pointer.has_grab(grab.serial()) {
            self.popup_grab = None;
        } else if grab.has_ended() {
            // Unsetting Smithay's pointer grab also restores the keyboard grab.
            self.popup_grab = None;
            pointer.unset_grab(
                self,
                SERIAL_COUNTER.next_serial(),
                Clock::<Monotonic>::new().now().as_millis(),
            );
        } else {
            let keyboard = seat.get_keyboard().unwrap();
            if keyboard.current_focus() != grab.current_grab() {
                keyboard.set_focus(self, grab.current_grab(), SERIAL_COUNTER.next_serial());
            }
        }
    }

    pub(super) fn xdg_commit(
        &mut self,
        surface: &WlSurface,
        buffer: &BufferUpdate,
        was_mapped: bool,
    ) -> bool {
        match get_role(surface) {
            Some(XDG_TOPLEVEL_ROLE) => {
                let Some(toplevel) = self
                    .shell
                    .toplevel_surfaces()
                    .iter()
                    .find(|t| t.wl_surface() == surface)
                else {
                    return false;
                };
                if matches!(buffer, BufferUpdate::Content(_)) {
                    return toplevel.ensure_configured();
                }
                if was_mapped && matches!(buffer, BufferUpdate::Detached) {
                    // Smithay's automatic unmap handling depends on its renderer.
                    // On remap the client must perform a new empty commit and ACK.
                    with_states(surface, |states| {
                        let mut xdg = states
                            .data_map
                            .get::<XdgToplevelSurfaceData>()
                            .unwrap()
                            .lock()
                            .unwrap();
                        let capabilities = xdg.current.capabilities.clone();
                        *xdg = Default::default();
                        xdg.current.capabilities = capabilities;
                        let mut cached = states.cached_state.get::<SurfaceCachedState>();
                        *cached.pending() = Default::default();
                        *cached.current() = Default::default();
                    });
                } else if !toplevel.is_initial_configure_sent() {
                    toplevel.send_configure();
                }
            }
            Some(XDG_POPUP_ROLE) => {
                self.popups.commit(surface);
                let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) else {
                    return false;
                };
                if matches!(buffer, BufferUpdate::Content(_)) {
                    return popup.ensure_configured();
                }
                if !popup.is_initial_configure_sent()
                    && let Err(error) = popup.send_configure()
                {
                    popup
                        .xdg_popup()
                        .post_error(xdg_wm_base::Error::InvalidSurfaceState, error.to_string());
                    return false;
                }
            }
            _ => {}
        }
        true
    }

    fn interactive_grab(
        &self,
        surface: &ToplevelSurface,
        seat: &wl_seat::WlSeat,
        serial: Serial,
    ) -> Option<(u32, [f64; 2])> {
        let pointer = Seat::<Self>::from_resource(seat)?.get_pointer()?;
        let start = pointer.with_grab(|active, grab| {
            (active == serial && grab.is::<ClickGrab<Self>>()).then(|| grab.start_data().clone())
        })??;
        (root_surface(start.focus?.0) == *surface.wl_surface())
            .then_some((start.button, [start.location.x, start.location.y]))
    }
}

impl XdgShellHandler for ProtocolState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelCreated(surface));
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        let valid_parent = surface.get_parent_surface().is_some_and(|parent| {
            self.shell
                .toplevel_surfaces()
                .iter()
                .any(|t| t.wl_surface() == &parent)
                || self.popups.find_popup(&parent).is_some()
        });
        if !valid_parent || self.popups.track_popup(surface.clone().into()).is_err() {
            surface.xdg_popup().post_error(
                xdg_wm_base::Error::InvalidPopupParent,
                "popup requires a live toplevel or popup parent",
            );
            return;
        }
        surface.with_pending_state(|state| {
            state.geometry = positioner
                .get_unconstrained_geometry(Rectangle::from_size(self.output_size.into()));
            state.positioner = positioner;
        });
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let popup = PopupKind::from(surface);
        let Ok(root) = find_popup_root_surface(&popup) else {
            return;
        };
        let Some(seat) = Seat::<Self>::from_resource(&seat) else {
            return;
        };
        let (Some(keyboard), Some(pointer)) = (seat.get_keyboard(), seat.get_pointer()) else {
            return;
        };
        // A serial is not a capability on its own. It must have originated from
        // input forwarded to this client, or be the serial of its existing grab.
        let authorized = self.last_press.as_ref().is_some_and(|(pressed, focus)| {
            if serial != *pressed || !focus.is_alive() {
                return false;
            }
            self.belongs_to(focus, &root)
        });
        let active_grab_authorized = pointer.has_grab(serial)
            && keyboard.has_grab(serial)
            && keyboard
                .current_focus()
                .is_some_and(|focus| self.belongs_to(&focus, &root));
        if !authorized && !active_grab_authorized {
            let _ = PopupManager::dismiss_popup(&root, &popup);
            return;
        }
        let Ok(grab) = self.popups.grab_popup(root, popup, &seat, serial) else {
            return;
        };
        self.last_press = None;
        // Replacing a parent pointer grab can unset its keyboard grab. Install
        // the child's keyboard grab only after that cleanup has run.
        pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Clear);
        keyboard.set_focus(self, grab.current_grab(), serial);
        keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        self.popup_grab = Some((seat, grab));
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.positioner = positioner;
            state.geometry = positioner
                .get_unconstrained_geometry(Rectangle::from_size(self.output_size.into()));
        });
        surface.send_repositioned(token);
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        if let Some((button, pointer)) = self.interactive_grab(&surface, &seat, serial) {
            self.events
                .push(WlEvent::MoveRequest(surface, button, pointer));
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        if let Some((button, pointer)) = self.interactive_grab(&surface, &seat, serial) {
            self.events
                .push(WlEvent::ResizeRequest(surface, button, pointer, edges));
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        output: Option<wl_output::WlOutput>,
    ) {
        self.events.push(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Fullscreen(output),
        ));
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.events
            .push(WlEvent::ToplevelRequest(surface, ToplevelRequest::Maximize));
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Unmaximize,
        ));
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Unfullscreen,
        ));
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        self.events
            .push(WlEvent::ToplevelRequest(surface, ToplevelRequest::Minimize));
    }

    fn ack_configure(&mut self, surface: WlSurface, configure: Configure) {
        self.events.push(WlEvent::ConfigureAck(surface, configure));
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelDestroyed(surface));
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        self.cleanup_popups();
        self.events.push(WlEvent::PopupDestroyed(surface));
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelChanged(surface));
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelChanged(surface));
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelChanged(surface));
    }
}

impl WaylandControl {
    pub fn configure(
        &mut self,
        surface: &ToplevelSurface,
        size: Option<[u32; 2]>,
        maximized: Option<bool>,
        fullscreen: Option<bool>,
        resizing: Option<bool>,
    ) -> Result<(), Box<dyn Error>> {
        let size = size
            .map(|[width, height]| {
                if width == 0 || height == 0 {
                    return Err(Box::<dyn Error>::from(
                        "configured window extent must be nonzero",
                    ));
                }
                Ok((i32::try_from(width)?, i32::try_from(height)?).into())
            })
            .transpose()?;
        surface.with_pending_state(|state| {
            state.size = size;
            for (flag, enabled) in [
                (xdg_toplevel::State::Maximized, maximized),
                (xdg_toplevel::State::Fullscreen, fullscreen),
                (xdg_toplevel::State::Resizing, resizing),
            ] {
                match enabled {
                    Some(true) => {
                        state.states.set(flag);
                    }
                    Some(false) => {
                        state.states.unset(flag);
                    }
                    None => {}
                }
            }
        });
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
        Ok(())
    }

    pub fn activate(&mut self, surface: &ToplevelSurface, active: bool) {
        surface.with_pending_state(|state| {
            if active {
                state.states.set(xdg_toplevel::State::Activated);
            } else {
                state.states.unset(xdg_toplevel::State::Activated);
            }
        });
        if surface.is_initial_configure_sent() {
            surface.send_pending_configure();
        }
    }

    pub fn close(&mut self, surface: &ToplevelSurface) {
        surface.send_close();
    }
}
