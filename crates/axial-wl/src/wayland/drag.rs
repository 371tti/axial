//! Smithay owns the grab and data transfer. A window follows the grab even
//! when the offer changes, and stops moving as soon as the grab ends.
use super::{ClientId, Logical, Point, ProtocolState, Seat, Serial, WaylandControl, WlSurface};
use smithay::{
    input::{
        dnd::{DnDGrab, DndGrabHandler, DndTarget, GrabType, Source},
        pointer::{ClickGrab, Focus},
    },
    reexports::{
        wayland_protocols::xdg::toplevel_drag::v1::server::{
            xdg_toplevel_drag_manager_v1::{self as manager, XdgToplevelDragManagerV1 as Manager},
            xdg_toplevel_drag_v1::{self as drag, XdgToplevelDragV1 as Drag},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, Resource,
            protocol::{
                wl_data_device::{self as device, WlDataDevice},
                wl_data_source::{self, WlDataSource},
            },
        },
    },
    utils::{Clock, Monotonic, SERIAL_COUNTER},
    wayland::{
        Dispatch2,
        selection::data_device::{DataDeviceUserData, DataSourceUserData, WaylandDndGrabHandler},
    },
};
use std::collections::{HashMap, hash_map::Entry};

type Input = Seat<ProtocolState>;

enum Usage {
    Ordinary,
    Toplevel(Manager, Phase),
}

enum Phase {
    Pending,
    Active(Input),
    Finished,
}

struct Attachment {
    root: WlSurface,
    offset: [i32; 2],
    pending_placement: bool,
}

#[derive(Default)]
pub(super) struct Drags {
    // start_drag supplies the origin. Smithay resolves the seat synchronously
    // in dnd_requested, and may reject the request without calling it.
    starting: Option<(WlDataSource, WlSurface)>,
    sources: HashMap<WlDataSource, Usage>,
    active: HashMap<Input, WlDataSource>,
    attached: HashMap<WlDataSource, Attachment>,
}

impl Drags {
    pub(super) fn detach(&mut self, root: &WlSurface) {
        self.attached.retain(|_, a| a.root != *root);
    }

    fn finish(&mut self, source: &WlDataSource) {
        self.attached.remove(source);
        if let Some(Usage::Toplevel(_, phase)) = self.sources.get_mut(source) {
            *phase = Phase::Finished;
        }
    }

    fn end_grab(&mut self, seat: &Input) {
        if let Some(source) = self.active.remove(seat) {
            self.finish(&source);
        }
    }
}

impl WaylandControl {
    pub fn dragged_toplevel(&self) -> Option<(&WlSurface, [i32; 2])> {
        let drags = &self.state.drags;
        let source = drags.active.get(&self.inputs[self.selected])?;
        let attached = drags.attached.get(source)?;
        Some((&attached.root, attached.offset))
    }

    /// Attach and map can arrive in either order, across several dispatches.
    pub fn take_drag_placement(&mut self, mapped: impl Fn(&WlSurface) -> bool) -> Option<String> {
        let drags = &mut self.state.drags;
        drags.active.iter().find_map(|(seat, source)| {
            let window = drags.attached.get_mut(source)?;
            if !window.pending_placement || !mapped(&window.root) {
                return None;
            }
            window.pending_placement = false;
            Some(seat.name().into())
        })
    }

    pub(super) fn drag_seat(&self, root: &WlSurface) -> Option<&str> {
        let drags = &self.state.drags;
        drags.active.iter().find_map(|(seat, source)| {
            (drags.attached.get(source)?.root == *root).then(|| seat.name())
        })
    }
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Manager, _>(1, ());
}
bind_global!(Manager);

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        manager: &Manager,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetXdgToplevelDrag { id, data_source } = request {
            let Entry::Vacant(entry) = state.drags.sources.entry(data_source.clone()) else {
                manager.post_error(manager::Error::InvalidSource, "data source already used");
                return;
            };
            entry.insert(Usage::Toplevel(manager.clone(), Phase::Pending));
            init.init(id, data_source);
        }
    }
}

impl Dispatch<Drag, WlDataSource> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        drag: &Drag,
        request: drag::Request,
        source: &WlDataSource,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if !matches!(
            state.drags.sources.get(source),
            Some(Usage::Toplevel(_, Phase::Pending | Phase::Active(_)))
        ) {
            return;
        }
        match request {
            drag::Request::Destroy => {
                drag.post_error(drag::Error::OngoingDrag, "drag has not ended")
            }
            drag::Request::Attach {
                toplevel,
                x_offset,
                y_offset,
            } => {
                let Entry::Vacant(entry) = state.drags.attached.entry(source.clone()) else {
                    drag.post_error(drag::Error::ToplevelAttached, "toplevel already attached");
                    return;
                };
                let Some(top) = state.shell.get_toplevel(&toplevel) else {
                    return;
                };
                entry.insert(Attachment {
                    root: top.wl_surface().clone(),
                    offset: [x_offset, y_offset],
                    pending_placement: true,
                });
            }
            _ => unreachable!("unhandled xdg_toplevel_drag_v1 request"),
        }
    }
}

impl Dispatch<WlDataDevice, DataDeviceUserData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        device: &WlDataDevice,
        request: device::Request,
        data: &DataDeviceUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let (source, origin) = match &request {
            device::Request::StartDrag { source, origin, .. } => (source.as_ref(), Some(origin)),
            device::Request::SetSelection { source, .. } => (source.as_ref(), None),
            _ => (None, None),
        };
        if let Some(source) = source
            && let Usage::Toplevel(manager, phase) = state
                .drags
                .sources
                .entry(source.clone())
                .or_insert(Usage::Ordinary)
        {
            if let (Some(origin), Phase::Pending) = (origin, phase) {
                state.drags.starting = Some((source.clone(), origin.clone()));
            } else {
                let message = "source reserved for a single drag";
                if manager.is_alive() {
                    manager.post_error(manager::Error::InvalidSource, message);
                } else {
                    device.post_error(device::Error::UsedSource, message);
                }
                return;
            }
        }
        data.request(state, client, device, request, display, init);
        if let Some((source, _)) = state.drags.starting.take() {
            state.drags.finish(&source);
            source.cancelled();
        }
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        device: &WlDataDevice,
        data: &DataDeviceUserData,
    ) {
        data.destroyed(state, client, device);
    }
}

impl Dispatch<WlDataSource, DataSourceUserData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        source: &WlDataSource,
        request: wl_data_source::Request,
        data: &DataSourceUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        data.request(state, client, source, request, display, init);
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        source: &WlDataSource,
        data: &DataSourceUserData,
    ) {
        if let Some(Usage::Toplevel(_, Phase::Active(seat))) = state.drags.sources.remove(source) {
            // A disconnected source must not keep the pointer grabbed until release.
            let pointer = seat
                .get_pointer()
                .expect("destroyed drag source has no seat pointer to ungrab");
            pointer.unset_grab(
                state,
                SERIAL_COUNTER.next_serial(),
                Clock::<Monotonic>::new().now().as_millis(),
            );
        }
        state.drags.attached.remove(source);
        data.destroyed(state, client, source);
    }
}

impl WaylandDndGrabHandler for ProtocolState {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        _: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        kind: GrabType,
    ) {
        match kind {
            GrabType::Pointer => {
                let pointer = seat
                    .get_pointer()
                    .expect("Smithay requested a pointer drag on a seat without a pointer");
                let start = pointer
                    .grab_start_data()
                    .expect("pointer drag serial has no matching grab start");
                if let Some((_, origin)) = &self.drags.starting
                    && (start.focus.as_ref().map(|(target, _)| &target.0) != Some(origin)
                        || pointer.with_grab(|_, g| g.is::<ClickGrab<Self>>()) != Some(true))
                {
                    return;
                }
                if let Some((source, _)) = self.drags.starting.take() {
                    let Some(Usage::Toplevel(_, phase)) = self.drags.sources.get_mut(&source)
                    else {
                        unreachable!("only a reserved source can start a toplevel drag")
                    };
                    *phase = Phase::Active(seat.clone());
                    self.drags.active.insert(seat.clone(), source);
                }
                pointer.set_grab(
                    self,
                    DnDGrab::new_pointer(&self.display, start, source, seat),
                    serial,
                    Focus::Clear,
                );
            }
            GrabType::Touch => {
                if self.drags.starting.is_some() {
                    return;
                }
                let touch = seat
                    .get_touch()
                    .expect("Smithay requested a touch drag on a seat without touch input");
                let start = touch
                    .grab_start_data()
                    .expect("touch drag serial has no matching grab start");
                touch.set_grab(
                    self,
                    DnDGrab::new_touch(&self.display, start, source, seat),
                    serial,
                );
            }
        }
    }
}

impl DndGrabHandler for ProtocolState {
    // A tab can land on the desktop without a recipient for its data.
    // Tell the client that the move ended before cancelling the transfer.
    #[cfg(axial_smithay)]
    fn report_unaccepted_drop(&self, seat: &Input) -> bool {
        self.drags
            .active
            .get(seat)
            .is_some_and(|source| self.drags.attached.contains_key(source))
    }

    fn dropped(
        &mut self,
        _: Option<DndTarget<'_, Self>>,
        _: bool,
        seat: Input,
        _: Point<f64, Logical>,
    ) {
        self.drags.end_grab(&seat);
    }

    fn cancelled(&mut self, seat: Input, _: Point<f64, Logical>) {
        self.drags.end_grab(&seat);
    }
}
