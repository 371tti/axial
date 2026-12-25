//! Parent-owned requests take effect together when Smithay applies the parent.
//! Smithay 0.7 otherwise restacks immediately and latches positions on the child.
use smithay::{
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, Resource, Weak,
        backend::ClientId,
        protocol::{
            wl_subsurface::{self, Request, WlSubsurface},
            wl_surface::{self, WlSurface},
        },
    },
    wayland::compositor::{
        SubsurfaceUserData, SurfaceData, SurfaceUserData, get_parent, is_sync_subsurface,
        with_states,
    },
};

use super::{Changes, ProtocolState, SurfaceInfo, WlEvent, pending_slot};

pub(in crate::wayland) enum ChildUpdate {
    Attach(Weak<WlSurface>, Weak<WlSurface>),
    Position(Weak<WlSubsurface>, [i32; 2]),
    Stack {
        role: Weak<WlSubsurface>,
        sibling: Weak<WlSurface>,
        above: bool,
    },
}

pub fn surface_position(data: &SurfaceData) -> Option<[i32; 2]> {
    data.data_map.get::<SurfaceInfo>()?.position.get()
}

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

impl ProtocolState {
    pub(super) fn apply_children(
        &mut self,
        client: &Client,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        for op in std::mem::take(&mut self.child_updates) {
            match op {
                ChildUpdate::Attach(surface, parent) => {
                    if let Ok(surface) = surface.upgrade()
                        && let Ok(parent) = parent.upgrade()
                        && get_parent(&surface).as_ref() == Some(&parent)
                    {
                        position(&surface, Some([0; 2]));
                    }
                }
                ChildUpdate::Position(role, at) => {
                    if let Ok(sub) = role.upgrade() {
                        position(
                            sub.data::<SubsurfaceUserData>()
                                .expect("subsurface has compositor state")
                                .surface(),
                            Some(at),
                        );
                    }
                }
                ChildUpdate::Stack {
                    role,
                    sibling,
                    above,
                } => {
                    let (Ok(sub), Ok(sibling)) = (role.upgrade(), sibling.upgrade()) else {
                        continue;
                    };
                    let data = sub
                        .data::<SubsurfaceUserData>()
                        .expect("subsurface has compositor state");
                    // A valid sibling may have lost its role since the request.
                    if !get_parent(data.surface()).is_some_and(|p| in_stack(&p, &sibling)) {
                        continue;
                    }
                    let request = if above {
                        Request::PlaceAbove { sibling }
                    } else {
                        Request::PlaceBelow { sibling }
                    };
                    smithay::wayland::Dispatch2::request(
                        data, self, client, &sub, request, display, init,
                    );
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
            Request::PlaceAbove { sibling } | Request::PlaceBelow { sibling } => {
                if sibling == surface || !in_stack(&parent, sibling) {
                    sub.post_error(
                        wl_subsurface::Error::BadSurface,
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
        let desync = matches!(request, Request::SetDesync) && is_sync_subsurface(surface);
        smithay::wayland::Dispatch2::request(data, state, client, sub, request, display, init);
        if desync && !is_sync_subsurface(surface) {
            // Flush the cached commits without consuming any pending wl_surface requests.
            smithay::wayland::Dispatch2::request(
                surface
                    .data::<SurfaceUserData>()
                    .expect("surface has compositor state"),
                state,
                client,
                surface,
                wl_surface::Request::Commit,
                display,
                init,
            );
            state.apply_children(client, display, init);
        }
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
