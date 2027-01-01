//! Parent-owned requests take effect together when Smithay applies the parent.
//! Smithay 0.7 otherwise restacks immediately and latches positions on the child.
use smithay::{
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, Resource, Weak,
        backend::ClientId,
        protocol::{
            wl_subsurface::{Request, WlSubsurface},
            wl_surface::WlSurface,
        },
    },
    wayland::compositor::{SubsurfaceUserData, SurfaceData, get_parent, with_states},
};

use super::{Changes, ProtocolState, SurfaceInfo, WlEvent, pending_slot};

pub(super) enum ChildUpdate {
    Attach(Weak<WlSurface>, Weak<WlSurface>),
    Position(Weak<WlSubsurface>, [i32; 2]),
    #[cfg(axial_smithay)]
    Stack {
        role: Weak<WlSubsurface>,
        sibling: Weak<WlSurface>,
        above: bool,
    },
}

pub fn surface_position(data: &SurfaceData) -> Option<[i32; 2]> {
    data.data_map.get::<SurfaceInfo>()?.position.get()
}

#[cfg(axial_smithay)]
fn in_stack(parent: &WlSurface, sibling: &WlSurface) -> bool {
    sibling == parent || get_parent(sibling).as_ref() == Some(parent)
}

fn position(surface: &WlSurface, at: Option<[i32; 2]>) {
    with_states(surface, |data| {
        if let Some(info) = data.data_map.get::<SurfaceInfo>() {
            info.position.set(at);
        }
    });
}

fn queue(parent: &WlSurface, op: ChildUpdate) {
    let Some(slot) = pending_slot(parent) else {
        return;
    };
    with_states(parent, |data| {
        let mut changes = data.cached_state.get::<Changes>();
        let pending = changes.pending();
        pending.children.push((op, slot));
        pending.changed.insert(super::Change::GEOMETRY);
    });
}

pub(super) fn attach(surface: &WlSurface, parent: &WlSurface) {
    position(surface, None);
    queue(
        parent,
        ChildUpdate::Attach(surface.downgrade(), parent.downgrade()),
    );
}

impl ChildUpdate {
    pub(super) fn apply(self) {
        match self {
            Self::Attach(surface, parent) => {
                if let Ok(surface) = surface.upgrade()
                    && let Ok(parent) = parent.upgrade()
                    && get_parent(&surface).as_ref() == Some(&parent)
                {
                    position(&surface, Some([0; 2]));
                }
            }
            Self::Position(role, at) => {
                if let Ok(sub) = role.upgrade() {
                    position(
                        sub.data::<SubsurfaceUserData>()
                            .expect("queued position refers to a wl_subsurface without role data")
                            .surface(),
                        Some(at),
                    );
                }
            }
            #[cfg(axial_smithay)]
            Self::Stack {
                role,
                sibling,
                above,
            } => {
                let (Ok(sub), Ok(sibling)) = (role.upgrade(), sibling.upgrade()) else {
                    return;
                };
                let data = sub
                    .data::<SubsurfaceUserData>()
                    .expect("queued restack refers to a wl_subsurface without role data");
                // A valid sibling may have lost its role since the request.
                if get_parent(data.surface()).is_some_and(|p| in_stack(&p, &sibling)) {
                    data.place_relative(&sibling, above)
                        .expect("validated subsurface and sibling no longer share a stack");
                }
            }
        }
    }
}

impl Dispatch<WlSubsurface, SubsurfaceUserData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        sub: &WlSubsurface,
        request: Request,
        data: &SubsurfaceUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let surface = data.surface();
        let Some(parent) = get_parent(surface) else {
            return;
        };
        match &request {
            Request::SetPosition { x, y } => {
                queue(&parent, ChildUpdate::Position(sub.downgrade(), [*x, *y]));
                return;
            }
            #[cfg(axial_smithay)]
            Request::PlaceAbove { sibling } | Request::PlaceBelow { sibling } => {
                if sibling == surface || !in_stack(&parent, sibling) {
                    sub.post_error(
                        smithay::reexports::wayland_server::protocol::wl_subsurface::Error::BadSurface,
                        "expected sibling or parent surface",
                    );
                    return;
                }
                queue(
                    &parent,
                    ChildUpdate::Stack {
                        role: sub.downgrade(),
                        sibling: sibling.downgrade(),
                        above: matches!(request, Request::PlaceAbove { .. }),
                    },
                );
                return;
            }
            _ => {}
        }
        smithay::wayland::Dispatch2::request(data, state, client, sub, request, display, init);
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        sub: &WlSubsurface,
        data: &SubsurfaceUserData,
    ) {
        smithay::wayland::Dispatch2::destroyed(data, state, client, sub);
        state.events.push_back(WlEvent::TreeChanged);
    }
}
