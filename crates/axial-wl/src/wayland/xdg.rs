mod dispatch;
pub(super) mod icon;

use std::error::Error;

use smithay::{
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, find_popup_root_surface,
        get_popup_toplevel_coords,
    },
    input::{
        Seat,
        pointer::{ClickGrab, Focus},
    },
    reexports::{
        wayland_protocols::xdg::shell::server::{xdg_positioner, xdg_toplevel, xdg_wm_base},
        wayland_server::{
            Resource,
            protocol::{wl_output, wl_seat, wl_surface::WlSurface},
        },
    },
    utils::{Clock, Logical, Monotonic, Rectangle, SERIAL_COUNTER, Serial},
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

impl WaylandControl {
    pub fn enable_system_bell(&self) {
        smithay::wayland::xdg_system_bell::XdgSystemBellState::new::<ProtocolState>(
            &self.state.display,
        );
    }
}

impl smithay::wayland::xdg_system_bell::XdgSystemBellHandler for ProtocolState {
    fn ring(&mut self, _: Option<WlSurface>) {
        let now = std::time::Instant::now();
        if self
            .last_bell
            .is_some_and(|last| now.duration_since(last) < std::time::Duration::from_millis(250))
        {
            return;
        }
        self.last_bell = Some(now);
        self.events.push_back(WlEvent::SystemBell);
    }
}
smithay::delegate_xdg_system_bell!(ProtocolState);

impl smithay::wayland::xdg_toplevel_tag::XdgToplevelTagHandler for ProtocolState {}
impl smithay::wayland::shell::xdg::dialog::XdgDialogHandler for ProtocolState {}
smithay::delegate_xdg_toplevel_tag!(ProtocolState);
smithay::delegate_xdg_dialog!(ProtocolState);

pub(super) fn root_surface(mut surface: WlSurface) -> WlSurface {
    while let Some(parent) = get_parent(&surface) {
        surface = parent;
    }
    surface
}

pub struct Popup {
    pub root: WlSurface,
    surface: PopupSurface,
    positioner: PositionerState,
    token: Option<u32>,
}

impl WaylandControl {
    pub fn popup_grab_seat(&self, popup: &Popup) -> Option<&str> {
        self.state.popup_grabs.iter().find_map(|(seat, grab)| {
            (grab.current_grab()?.0 == *popup.surface.wl_surface()).then(|| seat.name())
        })
    }

    /// Maximize and fullscreen carry no wl_seat. Among seats focused on this
    /// toplevel, prefer the most recent input actually delivered to its tree.
    pub fn toplevel_seat(&self, root: &WlSurface) -> Option<&str> {
        self.inputs
            .iter()
            .enumerate()
            .rev()
            .filter(|(i, seat)| {
                self.keyboard_focus_for(*i)
                    .is_some_and(|focus| self.state.belongs_to(&focus, root))
                    && self.state.destination(root, seat).is_some()
            })
            .max_by_key(|(_, seat)| {
                self.state
                    .last_input
                    .get(seat)
                    .filter(|(focus, _)| self.state.belongs_to(focus, root))
                    .map(|(_, at)| *at)
            })
            .map(|(_, seat)| seat.name())
    }
}

impl Popup {
    pub fn configure(self, bounds: Option<Rectangle<i32, Logical>>) {
        let Self {
            surface,
            positioner,
            token,
            ..
        } = self;
        if !surface.alive() || (token.is_none() && surface.is_initial_configure_sent()) {
            return;
        }
        let popup = PopupKind::from(surface.clone());
        let offset = get_popup_toplevel_coords(&popup);
        let direct = surface.get_parent_surface().as_ref() == Some(&self.root);
        surface.with_pending_state(|state| {
            state.positioner = positioner;
            let Some(mut bounds) = bounds else {
                state.geometry = positioner.get_geometry();
                return;
            };
            bounds.loc -= offset;
            state.geometry = if direct
                && positioner.anchor_edges == xdg_positioner::Anchor::None
                && positioner.gravity == xdg_positioner::Gravity::None
                && positioner.offset == Default::default()
            {
                let size = positioner.rect_size;
                Rectangle::new(
                    (
                        bounds.loc.x + (bounds.size.w - size.w) / 2,
                        bounds.loc.y + (bounds.size.h - size.h) / 2,
                    )
                        .into(),
                    size,
                )
            } else {
                positioner.get_unconstrained_geometry(bounds)
            };
        });
        if let Some(token) = token {
            surface.send_repositioned(token);
        } else if let Err(error) = surface.send_configure() {
            surface
                .xdg_popup()
                .post_error(xdg_wm_base::Error::InvalidSurfaceState, error.to_string());
        }
    }
}

impl ProtocolState {
    fn position_popup(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: Option<u32>,
    ) {
        let Ok(root) = find_popup_root_surface(&PopupKind::from(surface.clone())) else {
            return;
        };
        let request = Popup {
            root,
            surface,
            positioner,
            token,
        };
        if let Some((output, layer)) = self.layer_surfaces.get(&request.root) {
            let size = output
                .current_mode()
                .expect("layer output has a mode")
                .size
                .to_logical(1);
            let origin = smithay::desktop::layer_map_for_output(output)
                .layer_geometry(layer)
                .map(|rect| layer.bbox().loc - rect.loc)
                .unwrap_or_default();
            request.configure(Some(Rectangle::new(origin, size)));
        } else {
            self.events.push_back(WlEvent::Popup(request));
        }
    }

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
        for (seat, grab) in std::mem::take(&mut self.popup_grabs) {
            let pointer = seat.get_pointer().expect("seat provides a pointer");
            if !pointer.has_grab(grab.serial()) {
                continue;
            }
            if grab.has_ended() {
                pointer.unset_grab(
                    self,
                    SERIAL_COUNTER.next_serial(),
                    Clock::<Monotonic>::new().now().as_millis(),
                );
            } else {
                let keyboard = seat.get_keyboard().expect("seat provides a keyboard");
                if keyboard.current_focus() != grab.current_grab() {
                    keyboard.set_focus(self, grab.current_grab(), SERIAL_COUNTER.next_serial());
                }
                self.popup_grabs.insert(seat, grab);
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
                    .cloned()
                else {
                    return false;
                };
                // Both hints are double-buffered. Changing the two limits in
                // either order is legal if the committed range is consistent.
                let inconsistent = with_states(surface, |states| {
                    let mut cached = states.cached_state.get::<SurfaceCachedState>();
                    let attrs = cached.current();
                    (attrs.max_size.w != 0 && attrs.max_size.w < attrs.min_size.w)
                        || (attrs.max_size.h != 0 && attrs.max_size.h < attrs.min_size.h)
                });
                if inconsistent {
                    toplevel.xdg_toplevel().post_error(
                        xdg_toplevel::Error::InvalidSize,
                        "minimum size exceeds maximum size",
                    );
                    return false;
                }
                if matches!(buffer, BufferUpdate::Content(_) | BufferUpdate::Dmabuf(_)) {
                    let accepted = toplevel.ensure_configured();
                    if accepted && !was_mapped {
                        self.map_toplevel(&toplevel);
                    }
                    return accepted;
                }
                if was_mapped && matches!(buffer, BufferUpdate::Detached) {
                    self.unmap_toplevel(&toplevel);
                    // Smithay's automatic unmap handling depends on its renderer.
                    // On remap the client must perform a new empty commit and ACK.
                    with_states(surface, |states| {
                        let mut xdg = states
                            .data_map
                            .get::<XdgToplevelSurfaceData>()
                            .expect("toplevel has compositor state")
                            .lock()
                            .expect("XDG toplevel state lock is not poisoned");
                        let capabilities = xdg.current.capabilities.clone();
                        *xdg = Default::default();
                        xdg.current.capabilities = capabilities;
                        let mut cached = states.cached_state.get::<SurfaceCachedState>();
                        *cached.pending() = Default::default();
                        *cached.current() = Default::default();
                    });
                } else if !toplevel.is_initial_configure_sent() {
                    self.events.push_back(WlEvent::InitialConfigure(toplevel));
                }
            }
            Some(XDG_POPUP_ROLE) => {
                self.popups.commit(surface);
                let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) else {
                    // Smithay validates missing parents in its pre-commit hook.
                    // A dismissed popup can still have commits queued after popup_done.
                    return false;
                };
                if matches!(buffer, BufferUpdate::Content(_) | BufferUpdate::Dmabuf(_)) {
                    return popup.ensure_configured();
                }
                if !popup.is_initial_configure_sent() {
                    let positioner = popup.with_pending_state(|state| state.positioner);
                    self.position_popup(popup, positioner, None);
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
    ) -> Option<(String, u32, [f64; 2])> {
        let seat = self.input_seat(Seat::<Self>::from_resource(seat)?, &seat.client()?.id());
        let pointer = seat.get_pointer()?;
        let start = pointer.with_grab(|active, grab| {
            (active == serial && grab.is::<ClickGrab<Self>>()).then(|| grab.start_data().clone())
        })??;
        let (target, _) = start.focus?;
        (root_surface(target.0) == *surface.wl_surface()).then(|| {
            (
                seat.name().into(),
                start.button,
                [start.location.x, start.location.y],
            )
        })
    }
}

impl XdgShellHandler for ProtocolState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.events.push_back(WlEvent::ToplevelCreated(surface));
    }

    fn new_popup(&mut self, surface: PopupSurface, _: PositionerState) {
        let Some(parent_surface) = surface.get_parent_surface() else {
            // A layer-shell popup receives its parent through
            // zwlr_layer_surface_v1.get_popup immediately after this callback.
            return;
        };
        let valid_parent = {
            let parent = parent_surface;
            self.shell
                .toplevel_surfaces()
                .iter()
                .any(|t| t.wl_surface() == &parent)
                || self.popups.find_popup(&parent).is_some()
        };
        if !valid_parent || self.popups.track_popup(surface.clone().into()).is_err() {
            surface.xdg_popup().post_error(
                xdg_wm_base::Error::InvalidPopupParent,
                "popup requires a live toplevel or popup parent",
            );
        }
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let popup = PopupKind::from(surface);
        let Ok(root) = find_popup_root_surface(&popup) else {
            return;
        };
        let (Some(seat), Some(client)) = (Seat::<Self>::from_resource(&seat), seat.client()) else {
            return;
        };
        let seat = self.input_seat(seat, &client.id());
        let (Some(keyboard), Some(pointer)) = (seat.get_keyboard(), seat.get_pointer()) else {
            return;
        };
        // A serial is not a capability on its own. It must have originated from
        // input forwarded to this client, or be the serial of its existing grab.
        let authorized = self.last_press.get(&seat).is_some_and(
            |super::activation::Press {
                 serial: pressed,
                 release,
                 focus,
                 ..
             }| {
                if (serial != *pressed && *release != Some(serial)) || !focus.is_alive() {
                    return false;
                }
                self.belongs_to(focus, &root)
            },
        );
        let active_grab_authorized = pointer.has_grab(serial)
            && keyboard.has_grab(serial)
            && keyboard
                .current_focus()
                .is_some_and(|focus| self.belongs_to(&focus.0, &root));
        if !authorized && !active_grab_authorized {
            let _ = PopupManager::dismiss_popup(&root, &popup);
            return;
        }
        let Ok(grab) = self
            .popups
            .grab_popup(super::Target(root), popup, &seat, serial)
        else {
            return;
        };
        self.last_press.remove(&seat);
        // Replacing a parent pointer grab can unset its keyboard grab. Install
        // the child's keyboard grab only after that cleanup has run.
        pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Clear);
        keyboard.set_focus(self, grab.current_grab(), serial);
        keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        self.popup_grabs.insert(seat, grab);
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        self.position_popup(surface, positioner, Some(token));
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        if let Some((name, button, pointer)) = self.interactive_grab(&surface, &seat, serial) {
            self.events
                .push_back(WlEvent::DragRequest(name, surface, button, pointer, None));
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        if let Some((name, button, pointer)) = self.interactive_grab(&surface, &seat, serial) {
            // Translate XDG edges to World directions once (+X right, +Y up).
            use xdg_toplevel::ResizeEdge::*;
            let x = match edges {
                Left | TopLeft | BottomLeft => -1,
                Right | TopRight | BottomRight => 1,
                _ => 0,
            };
            let y = match edges {
                Top | TopLeft | TopRight => 1,
                Bottom | BottomLeft | BottomRight => -1,
                _ => 0,
            };
            self.events.push_back(WlEvent::DragRequest(
                name,
                surface,
                button,
                pointer,
                Some([x, y]),
            ));
        }
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, _: Option<wl_output::WlOutput>) {
        self.events.push_back(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Fullscreen(true),
        ));
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.events.push_back(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Maximized(true),
        ));
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.events.push_back(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Maximized(false),
        ));
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.events.push_back(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Fullscreen(false),
        ));
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        self.events.push_back(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Minimized(true),
        ));
    }

    fn ack_configure(&mut self, surface: WlSurface, _: Configure) {
        self.events.push_back(WlEvent::ConfigureAck(surface));
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        self.foreign.children.remove(surface.wl_surface());
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.foreign.remove_surface(surface.wl_surface());
        self.unmap_toplevel(&surface);
        self.events.push_back(WlEvent::ToplevelDestroyed(surface));
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.update_toplevel(&surface);
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.update_toplevel(&surface);
    }

    fn popup_destroyed(&mut self, _: PopupSurface) {
        self.cleanup_popups();
        self.events.push_back(WlEvent::TreeChanged);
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
        if let Some(value) = maximized {
            self.set_maximized(surface, value);
        }
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
        Ok(())
    }

    pub fn activate(&mut self, surface: &ToplevelSurface, active: bool) {
        self.set_activated(surface, active);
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
