//! A global name may be reused only after every notified registry is done with it.
use super::{
    Client, ClientId, DataInit, Dispatch, DisplayHandle, GlobalId, HashMap, HashSet,
    MAX_PROTOCOL_OBJECTS_PER_CLIENT, ObjectId, ProtocolState, Resource, WL_DISPLAY_NO_MEMORY,
};
use smithay::reexports::wayland_server::{
    GlobalDispatch, New,
    protocol::{
        __interfaces::WL_DISPLAY_INTERFACE,
        wl_fixes::{self, WlFixes},
    },
};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Listener {
    bindings: usize,
    waiting: HashSet<(u32, ObjectId)>,
}

struct Removal {
    global: GlobalId,
    remaining: usize,
    grace: Instant,
}

#[derive(Default)]
pub(super) struct Removals {
    listeners: HashMap<ClientId, Listener>,
    globals: HashMap<u32, Removal>,
    pub(super) dead: HashSet<ClientId>,
    next: Option<Instant>,
}

impl Removals {
    pub fn retire(&mut self, display: &DisplayHandle, global: GlobalId) {
        let handle = display.backend_handle();
        let (name, recipients) =
            handle.retire_global::<ProtocolState>(global.clone(), &mut self.dead);
        let grace = Instant::now() + Duration::from_secs(5);
        let mut remaining = 0;
        for (client, registry) in recipients {
            if self.dead.contains(&client) {
                continue;
            }
            let listener = self.listeners.entry(client.clone()).or_default();
            if listener.waiting.len() >= MAX_PROTOCOL_OBJECTS_PER_CLIENT {
                let display = handle
                    .object_for_protocol_id(client.clone(), &WL_DISPLAY_INTERFACE, 1)
                    .expect(
                        "global removal limit error requires the registry owner's wl_display@1",
                    );
                handle.post_error(
                    display,
                    WL_DISPLAY_NO_MEMORY,
                    c"too many unacknowledged global removals".into(),
                );
                self.dead.insert(client);
                continue;
            }
            if listener.bindings == 0 {
                self.next.get_or_insert(grace);
            }
            assert!(
                listener.waiting.insert((name, registry)),
                "registry already awaits removal of global {name}"
            );
            remaining += 1;
        }
        if remaining == 0 {
            display.remove_global::<ProtocolState>(global);
            return;
        }
        self.globals.insert(
            name,
            Removal {
                global,
                remaining,
                grace,
            },
        );
    }

    // A pending listener can switch between the grace period and explicit
    // acknowledgements when the first or last v2 binding changes.
    fn reschedule(&mut self) {
        self.next = self
            .listeners
            .values()
            .filter(|l| l.bindings == 0)
            .flat_map(|l| &l.waiting)
            .map(|(name, _)| self.globals[name].grace)
            .min();
    }

    fn complete(&mut self, display: &DisplayHandle, name: u32) {
        let entry = self
            .globals
            .get_mut(&name)
            .expect("completed registry notification has no pending global removal");
        entry.remaining -= 1;
        if entry.remaining == 0 {
            let entry = self
                .globals
                .remove(&name)
                .expect("last registry acknowledgement lost its pending global removal");
            display.remove_global::<ProtocolState>(entry.global);
            if self.globals.is_empty() {
                self.next = None;
            }
        }
    }

    pub fn disconnected(&mut self, display: &DisplayHandle, client: &ClientId) {
        self.dead.remove(client);
        if let Some(listener) = self.listeners.remove(client) {
            for (name, _) in listener.waiting {
                self.complete(display, name);
            }
            if listener.bindings == 0 {
                self.reschedule();
            }
        }
    }

    pub fn expire(&mut self, display: &DisplayHandle, now: Instant) -> Option<Instant> {
        if self.next.is_some_and(|at| at <= now) {
            self.next = None;
            // Only legacy connections need a timer. Slow v2 peers may still have binds in flight.
            self.listeners.retain(|_, listener| {
                if listener.bindings > 0 {
                    return true;
                }
                listener.waiting.retain(|(name, _)| {
                    let entry = self
                        .globals
                        .get_mut(name)
                        .expect("legacy registry timer refers to a missing global removal");
                    if entry.grace <= now {
                        entry.remaining -= 1;
                        false
                    } else {
                        self.next = Some(self.next.map_or(entry.grace, |at| at.min(entry.grace)));
                        true
                    }
                });
                !listener.waiting.is_empty()
            });
            self.globals.retain(|_, entry| {
                if entry.remaining == 0 {
                    display.remove_global::<ProtocolState>(entry.global.clone());
                }
                entry.remaining != 0
            });
        }
        self.next
    }
}

impl GlobalDispatch<WlFixes, ()> for ProtocolState {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        id: New<WlFixes>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        if init.init(id, ()).version() >= 2 {
            let removals = &mut state.retired_outputs;
            let listener = removals.listeners.entry(client.id()).or_default();
            listener.bindings += 1;
            if listener.bindings == 1 && !listener.waiting.is_empty() {
                removals.reschedule();
            }
        }
    }
}

impl Dispatch<WlFixes, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        fixes: &WlFixes,
        request: wl_fixes::Request,
        _: &(),
        display: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let removals = &mut state.retired_outputs;
        let listener = removals.listeners.get_mut(&client.id());
        match request {
            wl_fixes::Request::AckGlobalRemove { registry, name } => {
                if listener.is_some_and(|l| l.waiting.remove(&(name, registry.id()))) {
                    removals.complete(display, name);
                } else {
                    fixes.post_error(
                        wl_fixes::Error::InvalidAckRemove,
                        "global removal was not pending for this registry",
                    );
                }
            }
            wl_fixes::Request::DestroyRegistry { registry } => {
                let id = registry.id();
                display
                    .backend_handle()
                    .destroy_object::<Self>(&id)
                    .expect("wl_fixes.destroy_registry could not destroy the supplied registry");
                if let Some(listener) = listener {
                    let removed: Vec<_> = listener.waiting.extract_if(|(_, r)| *r == id).collect();
                    if listener.bindings == 0 && !removed.is_empty() {
                        if listener.waiting.is_empty() {
                            removals.listeners.remove(&client.id());
                        }
                        removals.reschedule();
                    }
                    for (name, _) in removed {
                        removals.complete(display, name);
                    }
                }
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, client: ClientId, fixes: &WlFixes, _: &()) {
        if fixes.version() >= 2 {
            let removals = &mut state.retired_outputs;
            if let Some(listener) = removals.listeners.get_mut(&client) {
                listener.bindings -= 1;
                if listener.bindings == 0 {
                    if listener.waiting.is_empty() {
                        removals.listeners.remove(&client);
                    } else {
                        removals.reschedule();
                    }
                }
            }
        }
    }
}
