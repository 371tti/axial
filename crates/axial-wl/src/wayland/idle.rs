use super::{ProtocolState, Seat, WaylandControl, WlSurface};
use smithay::{
    delegate_idle_inhibit,
    reexports::{
        wayland_protocols::ext::idle_notify::v1::server::{
            ext_idle_notification_v1::ExtIdleNotificationV1 as Notification,
            ext_idle_notifier_v1::{ExtIdleNotifierV1 as Notifier, Request},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, backend::ClientId,
        },
    },
    wayland::idle_inhibit::{IdleInhibitHandler, IdleInhibitManagerState},
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use wayland_protocols_plasma::idle::server::{
    org_kde_kwin_idle::{self as kde, OrgKdeKwinIdle as KdeIdle},
    org_kde_kwin_idle_timeout::{self as timer, OrgKdeKwinIdleTimeout as Timer},
};

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Notifier, _>(2, ());
    display.create_global::<ProtocolState, KdeIdle, _>(1, ());
    IdleInhibitManagerState::new::<ProtocolState>(display);
}

#[derive(Default)]
pub(super) struct Idle {
    watches: Vec<Watch>,
    inhibitors: HashMap<WlSurface, usize>,
    inhibited: bool,
}

enum Listener {
    Ext(Notification),
    Kde(Timer),
}

struct Watch {
    resource: Listener,
    seat: Seat<ProtocolState>,
    input_only: bool,
    timeout: Duration,
    // None between idled and resumed.
    deadline: Option<Instant>,
}

delegate_idle_inhibit!(ProtocolState);

impl IdleInhibitHandler for ProtocolState {
    fn inhibit(&mut self, surface: WlSurface) {
        *self.idle.inhibitors.entry(surface).or_default() += 1;
    }
    fn uninhibit(&mut self, surface: WlSurface) {
        if let Some(count) = self.idle.inhibitors.get_mut(&surface) {
            *count -= 1;
            if *count == 0 {
                self.idle.inhibitors.remove(&surface);
            }
        }
    }
}

impl GlobalDispatch<Notifier, ()> for ProtocolState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Notifier>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, ());
    }
}

impl Dispatch<Notifier, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Notifier,
        request: Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let (id, timeout, seat, input_only) = match request {
            Request::GetIdleNotification { id, timeout, seat } => (id, timeout, seat, false),
            Request::GetInputIdleNotification { id, timeout, seat } => (id, timeout, seat, true),
            _ => return,
        };
        state
            .idle
            .watch(Listener::Ext(init.init(id, ())), &seat, timeout, input_only);
    }
}

impl GlobalDispatch<KdeIdle, ()> for ProtocolState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<KdeIdle>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, ());
    }
}

impl Dispatch<KdeIdle, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &KdeIdle,
        req: kde::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let kde::Request::GetIdleTimeout { id, seat, timeout } = req {
            state
                .idle
                .watch(Listener::Kde(init.init(id, ())), &seat, timeout, false);
        }
    }
}

impl Dispatch<Timer, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        timer: &Timer,
        req: timer::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        // Simulated activity affects this timer alone, never the lock timer of another client.
        if let timer::Request::SimulateUserActivity = req
            && let Some(watch) = state
                .idle
                .watches
                .iter_mut()
                .find(|w| matches!(&w.resource, Listener::Kde(t) if t == timer))
        {
            watch.activity(Instant::now());
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, timer: &Timer, _: &()) {
        state
            .idle
            .watches
            .retain(|w| !matches!(&w.resource, Listener::Kde(t) if t == timer));
    }
}

impl Watch {
    fn activity(&mut self, now: Instant) {
        if self.deadline.replace(now + self.timeout).is_none() {
            match &self.resource {
                Listener::Ext(n) => n.resumed(),
                Listener::Kde(t) => t.resumed(),
            }
        }
    }
}

impl Dispatch<Notification, ()> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &Notification,
        _: <Notification as smithay::reexports::wayland_server::Resource>::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
    fn destroyed(state: &mut Self, _: ClientId, object: &Notification, _: &()) {
        state
            .idle
            .watches
            .retain(|w| !matches!(&w.resource, Listener::Ext(n) if n == object));
    }
}

impl WaylandControl {
    pub fn input_activity(&mut self) {
        let now = Instant::now();
        for watch in &mut self.state.idle.watches {
            if watch.seat == self.inputs[self.selected] {
                watch.activity(now);
            }
        }
    }

    pub fn check_inhibitors(&self) -> bool {
        let idle = &self.state.idle;
        !self.locked()
            && !idle.inhibitors.is_empty()
            && idle
                .watches
                .iter()
                .any(|w| !w.input_only && w.deadline.is_some())
    }

    pub fn inhibits_idle(&self, surface: &WlSurface) -> bool {
        self.state.idle.inhibitors.contains_key(surface)
    }

    pub fn idle_deadline(&mut self, now: Instant, inhibited: bool) -> Option<Instant> {
        let idle = &mut self.state.idle;
        let was_inhibited = std::mem::replace(&mut idle.inhibited, inhibited);
        idle.watches
            .iter_mut()
            .filter_map(|watch| {
                let deadline = watch.deadline.as_mut()?;
                if !watch.input_only {
                    if inhibited {
                        return None;
                    }
                    if was_inhibited {
                        *deadline = now + watch.timeout;
                    }
                }
                if now < *deadline {
                    return Some(*deadline);
                }
                match &watch.resource {
                    Listener::Ext(n) => n.idled(),
                    Listener::Kde(t) => t.idle(),
                }
                watch.deadline = None;
                None
            })
            .min()
    }
}

impl Idle {
    fn watch(
        &mut self,
        resource: Listener,
        seat: &smithay::reexports::wayland_server::protocol::wl_seat::WlSeat,
        timeout: u32,
        input_only: bool,
    ) {
        let timeout = Duration::from_millis(timeout.into());
        self.watches.push(Watch {
            resource,
            seat: Seat::from_resource(seat).unwrap(),
            input_only,
            timeout,
            deadline: Some(Instant::now() + timeout),
        });
    }

    pub(super) fn forget(&mut self, surface: &WlSurface) {
        self.inhibitors.remove(surface);
    }
}
