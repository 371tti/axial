use super::{ClientState, PointerHandle, ProtocolState, Serial, WaylandControl, WlSurface};
use smithay::reexports::{
    wayland_protocols::wp::pointer_warp::v1::server::wp_pointer_warp_v1::{
        Request, WpPointerWarpV1,
    },
    wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource},
};
use smithay::wayland::pointer_constraints::{PointerConstraint, with_pointer_constraint};

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, WpPointerWarpV1, _>(1, ());
}

// A forwarded pointer's enter serial belongs to the source Seat, while its
// wl_pointer belongs to the wire Seat. A leave invalidates pending warps too.
pub(super) struct Enter {
    pub wire: PointerHandle<ProtocolState>,
    pub surface: WlSurface,
    pub serial: Serial,
    pub local: smithay::utils::Point<f64, smithay::utils::Logical>,
    pub pending: Option<[f64; 2]>,
}

impl Enter {
    pub(super) fn send_enter(
        &self,
        client: &Client,
        pointer: &smithay::reexports::wayland_server::protocol::wl_pointer::WlPointer,
    ) {
        let scale = client
            .get_data::<ClientState>()
            .expect("registered client")
            .compositor
            .client_scale();
        pointer.enter(
            self.serial.into(),
            &self.surface,
            self.local.x * scale,
            self.local.y * scale,
        );
    }
}

bind_global!(WpPointerWarpV1);

impl Dispatch<WpPointerWarpV1, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        _: &WpPointerWarpV1,
        request: Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Request::WarpPointer {
            surface,
            pointer,
            x,
            y,
            serial,
        } = request
        else {
            return;
        };
        let Some(wire) = PointerHandle::from_resource(&pointer) else {
            return;
        };
        let Some(enter) = state.pointer_enters.values_mut().find(|enter| {
            enter.serial == serial.into() && enter.wire == wire && enter.surface == surface
        }) else {
            return;
        };
        let scale = client
            .get_data::<ClientState>()
            .expect("client has initialized protocol state")
            .compositor
            .client_scale();
        enter.pending = Some([x / scale, y / scale]);
    }
}

impl WaylandControl {
    pub fn take_pointer_warp(&mut self) -> Option<(String, WlSurface, [f64; 2])> {
        self.state
            .pointer_enters
            .iter_mut()
            .find_map(|(seat, enter)| {
                let local = enter.pending.take()?;
                if !enter.surface.is_alive() {
                    return None;
                }
                // Look up the constraint on the client's wire pointer. A warp
                // cannot activate or deactivate a lock on behalf of the user.
                let allowed = with_pointer_constraint(&enter.surface, &enter.wire, |constraint| {
                    match constraint.as_deref() {
                        None => true,
                        Some(PointerConstraint::Locked(_)) => false,
                        Some(PointerConstraint::Confined(c)) => c.region().is_none_or(|r| {
                            r.contains((local[0].floor() as i32, local[1].floor() as i32))
                        }),
                    }
                });
                allowed.then(|| (seat.name().into(), enter.surface.clone(), local))
            })
    }
}
