//! The accepted lock object owns the session. Destroying it cannot unlock it.
use super::{
    BufferUpdate, Changes, ProtocolState, SurfaceInfo, WaylandControl, WlEvent, WlSurface,
    with_states,
};
use smithay::{
    reexports::{
        wayland_protocols::ext::session_lock::v1::server::{
            ext_session_lock_manager_v1::{self as manager, ExtSessionLockManagerV1 as Manager},
            ext_session_lock_surface_v1::{self as role, ExtSessionLockSurfaceV1 as Role},
            ext_session_lock_v1::{self as lock, ExtSessionLockV1 as Lock},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            backend::{ClientId, ObjectId},
        },
    },
    utils::SERIAL_COUNTER,
    wayland::compositor::give_role,
};
use std::collections::{HashMap, HashSet};

pub(in crate::wayland) struct Session {
    owner: Lock,
    confirmed: bool,
    covered: HashSet<usize>,
    surfaces: HashMap<usize, LockView>,
}

struct LockView {
    surface: WlSurface,
    role: Role,
    serial: u32,
    acked: bool,
    size: [u32; 2],
}

pub(in crate::wayland) fn register(handle: &DisplayHandle) {
    handle.create_global::<ProtocolState, Manager, _>(1, ());
}

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn can_view(client: Client, _: &()) -> bool {
        client
            .get_data::<super::ClientState>()
            .is_some_and(|s| s.capture.get().is_none())
    }
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, ());
    }
}

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Manager,
        req: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let manager::Request::Lock { id } = req else {
            return;
        };
        let owner = init.init(id, ());
        if state.lock.is_some() {
            owner.finished();
            return;
        }
        if let Some(client) = owner.client() {
            state.routes.remove(&client.id());
        }
        state.lock = Some(Session {
            owner,
            confirmed: false,
            covered: HashSet::new(),
            surfaces: HashMap::new(),
        });
        state.lock_outputs(true);
        state.events.push_back(WlEvent::LockChanged);
    }
}

impl Dispatch<Lock, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        owner: &Lock,
        req: lock::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let active = state
            .lock
            .as_mut()
            .filter(|session| session.owner == *owner);
        match req {
            lock::Request::UnlockAndDestroy => {
                if !active.is_some_and(|s| s.confirmed) {
                    owner.post_error(lock::Error::InvalidUnlock, "this lock was not confirmed");
                    return;
                }
                state.lock = None;
                state.lock_outputs(false);
                state.events.push_back(WlEvent::LockChanged);
            }
            lock::Request::Destroy => {
                if active.is_some_and(|s| s.confirmed) {
                    owner.post_error(lock::Error::InvalidDestroy, "unlock required");
                }
            }
            lock::Request::GetLockSurface {
                id,
                surface,
                output,
            } => {
                let role = init.init(id, ());
                let Some(session) = active else { return };
                let Some(index) = state.outputs.iter().position(|o| o.owns(&output)) else {
                    return;
                };
                if session.surfaces.contains_key(&index) {
                    owner.post_error(lock::Error::DuplicateOutput, "duplicate output");
                    return;
                }
                if give_role(&surface, "ext_session_lock_surface_v1").is_err() {
                    owner.post_error(lock::Error::Role, "surface already has a role");
                    return;
                }
                if with_states(&surface, |s| {
                    s.data_map
                        .get::<SurfaceInfo>()
                        .is_some_and(|i| i.buffer.get().is_some())
                        || !matches!(
                            s.cached_state.get::<Changes>().pending().buffer,
                            BufferUpdate::Unchanged
                        )
                }) {
                    owner.post_error(
                        lock::Error::AlreadyConstructed,
                        "lock surface already has a buffer",
                    );
                    return;
                }
                let mode = state.outputs[index].current_mode().unwrap();
                let size = [mode.size.w as u32, mode.size.h as u32];
                let serial = SERIAL_COUNTER.next_serial().into();
                role.configure(serial, size[0], size[1]);
                session.surfaces.insert(
                    index,
                    LockView {
                        surface,
                        role,
                        serial,
                        acked: false,
                        size,
                    },
                );
            }
            _ => {}
        }
    }
}

impl Dispatch<Role, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        role: &Role,
        req: role::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let role::Request::AckConfigure { serial } = req
            && let Some(view) = state
                .lock
                .as_mut()
                .and_then(|s| s.surfaces.values_mut().find(|v| v.role == *role))
        {
            if view.acked || view.serial != serial {
                role.post_error(role::Error::InvalidSerial, "invalid configure serial");
                return;
            }
            view.acked = true;
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, role: &Role, _: &()) {
        if let Some(session) = &mut state.lock {
            session.surfaces.retain(|_, v| v.role != *role);
            state.events.push_back(WlEvent::TreeChanged);
        }
    }
}

impl Session {
    pub(super) fn validate(&self, surface: &WlSurface, size: Option<[u32; 2]>) -> bool {
        let Some(view) = self.surfaces.values().find(|v| v.surface == *surface) else {
            return true;
        };
        if !view.acked {
            view.role.post_error(
                role::Error::CommitBeforeFirstAck,
                "ack configure before commit",
            );
        } else if size.is_none() {
            view.role
                .post_error(role::Error::NullBuffer, "missing lock buffer");
        } else if size != Some(view.size) {
            view.role.post_error(
                role::Error::DimensionsMismatch,
                "lock buffer must cover output",
            );
        } else {
            return true;
        }
        false
    }

    pub(in crate::wayland) fn disconnect(&mut self, i: usize) {
        self.covered.remove(&i);
        self.surfaces.remove(&i);
    }
}

impl WaylandControl {
    pub fn locked(&self) -> bool {
        self.state.lock.is_some()
    }
    pub fn lock_id(&self) -> Option<ObjectId> {
        self.state.lock.as_ref().map(|s| s.owner.id())
    }
    pub fn lock_surface(&self, index: usize) -> Option<WlSurface> {
        let view = self.state.lock.as_ref()?.surfaces.get(&index)?;
        (view.role.is_alive() && view.surface.is_alive()).then(|| view.surface.clone())
    }
    pub fn covered(&mut self, index: usize, owner: Option<ObjectId>) {
        if let Some(session) = &mut self.state.lock
            && Some(session.owner.id()) == owner
        {
            session.covered.insert(index);
        }
    }
    pub fn confirm_lock(&mut self) {
        if let Some(session) = &mut self.state.lock
            && !session.confirmed
            && self
                .state
                .output_globals
                .iter()
                .enumerate()
                .all(|(i, g)| g.is_none() || session.covered.contains(&i))
        {
            session.confirmed = true;
            session.owner.locked();
        }
    }
    pub fn release_grabs(&mut self, time: u32) {
        self.state.popup_grabs.remove(&self.inputs[self.selected]);
        self.keyboard.unset_grab(&mut self.state);
        self.pointer
            .unset_grab(&mut self.state, SERIAL_COUNTER.next_serial(), time);
        self.focus(None);
        self.pointer_motion([0.; 2], None, time);
    }
}
