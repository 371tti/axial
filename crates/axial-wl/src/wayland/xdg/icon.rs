use super::ProtocolState;
use smithay::{
    reexports::{
        wayland_protocols::xdg::toplevel_icon::v1::server::{
            xdg_toplevel_icon_manager_v1::{self as manager, XdgToplevelIconManagerV1 as Manager},
            xdg_toplevel_icon_v1::{self as icon, XdgToplevelIconV1 as Icon},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId,
            delegate_global_dispatch,
        },
    },
    wayland::xdg_toplevel_icon::{
        XdgToplevelIconHandler, XdgToplevelIconManager as Icons, XdgToplevelIconManagerUserData,
        XdgToplevelIconUserData as Data,
    },
};

impl XdgToplevelIconHandler for ProtocolState {}
delegate_global_dispatch!(ProtocolState: [Manager: XdgToplevelIconManagerUserData] => Icons);

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &Manager,
        req: manager::Request,
        data: &(),
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::SetIcon {
            icon: Some(icon), ..
        } = &req
        {
            state.assigned_icons.insert(icon.id());
        }
        <Icons as Dispatch<_, _, Self>>::request(state, client, manager, req, data, display, init);
    }
}

impl Dispatch<Icon, Data> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        icon: &Icon,
        req: icon::Request,
        data: &Data,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        // Smithay 0.7 reports Immutable but continues into a debug assertion.
        if !matches!(req, icon::Request::Destroy) && state.assigned_icons.contains(&icon.id()) {
            icon.post_error(
                icon::Error::Immutable,
                "icon already assigned to a toplevel",
            );
            return;
        }
        <Icons as Dispatch<_, _, Self>>::request(state, client, icon, req, data, display, init);
    }

    fn destroyed(state: &mut Self, client: ClientId, icon: &Icon, data: &Data) {
        state.assigned_icons.remove(&icon.id());
        <Icons as Dispatch<_, _, Self>>::destroyed(state, client, icon, data);
    }
}
