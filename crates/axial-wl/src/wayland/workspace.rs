//! Axial has one World. Every desktop output is a view into that same workspace.
use super::{Output, ProtocolState, screencopy::access};
use smithay::reexports::{
    wayland_protocols::ext::workspace::v1::server::{
        ext_workspace_group_handle_v1::{self as group, ExtWorkspaceGroupHandleV1 as Group},
        ext_workspace_handle_v1::{self as workspace, ExtWorkspaceHandleV1 as Workspace},
        ext_workspace_manager_v1::{self as manager, ExtWorkspaceManagerV1 as Manager},
    },
    wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        backend::ClientId, protocol::wl_output::WlOutput,
    },
};
use wayland_protocols_plasma::{
    output_order::v1::server::kde_output_order_v1::KdeOutputOrderV1 as Order,
    primary_output::v1::server::kde_primary_output_v1::KdePrimaryOutputV1 as Primary,
};

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Order, _>(1, ());
    display.create_global::<ProtocolState, Primary, _>(2, ());
    display.create_global::<ProtocolState, Manager, _>(1, ());
}

#[derive(Default)]
pub(super) struct Desktop {
    orders: Vec<Order>,
    primaries: Vec<Primary>,
    groups: Vec<(Manager, Group)>,
}

impl ProtocolState {
    fn desktop_outputs(&self) -> impl Iterator<Item = &Output> {
        self.outputs
            .iter()
            .zip(&self.output_globals)
            .filter_map(|(output, global)| global.as_ref().map(|_| output))
            .chain(self.viewport_outputs.values().map(|(output, _)| output))
    }

    fn send_order(&self, order: &Order) {
        for output in self.desktop_outputs() {
            order.output(output.name());
        }
        order.done();
    }

    fn send_primary(&self, primary: &Primary) {
        if let Some(output) = self.desktop_outputs().next() {
            primary.primary_output(output.name());
        }
    }

    pub(super) fn desktop_changed(&self) {
        for order in &self.desktop.orders {
            self.send_order(order);
        }
        for primary in &self.desktop.primaries {
            self.send_primary(primary);
        }
    }

    pub(super) fn workspace_enter_output(&self, output: &Output, resource: &WlOutput) {
        // A bind for a global already withdrawn can still be in flight.
        if !self.desktop_outputs().any(|o| o == output) {
            return;
        }
        for (manager, group) in &self.desktop.groups {
            if group.id().same_client_as(&resource.id()) {
                group.output_enter(resource);
                manager.done();
            }
        }
    }

    pub(super) fn workspace_leave_output(&self, output: &Output) {
        for (manager, group) in &self.desktop.groups {
            let Some(client) = group.client() else {
                continue;
            };
            let mut resources = output.client_outputs(&client).peekable();
            if resources.peek().is_some() {
                for resource in resources {
                    group.output_leave(&resource);
                }
                manager.done();
            }
        }
    }
}

// The two KDE notifiers send a snapshot on bind and only accept destruction.
macro_rules! notifier {
    ($ty:ty, $list:ident, $send:ident) => {
        impl GlobalDispatch<$ty, ()> for ProtocolState {
            fn can_view(client: Client, _: &()) -> bool {
                access(&client).is_none()
            }
            fn bind(
                state: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                id: New<$ty>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                let resource = init.init(id, ());
                state.$send(&resource);
                state.desktop.$list.push(resource);
            }
        }
        impl Dispatch<$ty, ()> for ProtocolState {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &$ty,
                _: <$ty as Resource>::Request,
                _: &(),
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
            fn destroyed(state: &mut Self, _: ClientId, resource: &$ty, _: &()) {
                state.desktop.$list.retain(|r| r != resource);
            }
        }
    };
}
notifier!(Order, orders, send_order);
notifier!(Primary, primaries, send_primary);

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn can_view(client: Client, _: &()) -> bool {
        access(&client).is_none()
    }
    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        client: &Client,
        id: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        let manager = init.init(id, ());
        let Ok(group) = client.create_resource::<Group, _, Self>(display, 1, ()) else {
            return;
        };
        let Ok(world) = client.create_resource::<Workspace, _, Self>(display, 1, ()) else {
            return;
        };
        manager.workspace_group(&group);
        group.capabilities(group::GroupCapabilities::empty());
        manager.workspace(&world);
        world.id("axial-world".into());
        world.name("World".into());
        world.capabilities(workspace::WorkspaceCapabilities::empty());
        world.state(workspace::State::Active);
        group.workspace_enter(&world);
        for output in state.desktop_outputs() {
            for resource in output.client_outputs(client) {
                group.output_enter(&resource);
            }
        }
        manager.done();
        state.desktop.groups.push((manager, group));
    }
}

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        manager: &Manager,
        req: manager::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::Stop = req {
            state.desktop.groups.retain(|(m, _)| m != manager);
            manager.finished();
        }
    }
}

// No workspace editing capabilities are advertised.
impl Dispatch<Group, ()> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &Group,
        _: group::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
    fn destroyed(state: &mut Self, _: ClientId, group: &Group, _: &()) {
        state.desktop.groups.retain(|(_, g)| g != group);
    }
}
impl Dispatch<Workspace, ()> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &Workspace,
        _: workspace::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
