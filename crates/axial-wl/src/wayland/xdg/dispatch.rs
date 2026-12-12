//! Validate requests that Smithay 0.7 otherwise silently accepts or ignores.
use smithay::{
    reexports::{
        wayland_protocols::xdg::shell::server::{
            xdg_popup::XdgPopup,
            xdg_positioner::{self, XdgPositioner},
            xdg_surface::{self, XdgSurface},
            xdg_toplevel::{self, XdgToplevel},
            xdg_wm_base::XdgWmBase,
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum, backend::ClientId,
            delegate_dispatch, delegate_global_dispatch,
        },
    },
    wayland::shell::xdg::{
        XdgPositionerUserData, XdgShellState, XdgShellSurfaceUserData, XdgSurfaceUserData,
        XdgWmBaseUserData,
    },
};

use super::ProtocolState;

delegate_global_dispatch!(ProtocolState: [XdgWmBase: ()] => XdgShellState);
delegate_dispatch!(ProtocolState: [XdgWmBase: XdgWmBaseUserData] => XdgShellState);
delegate_dispatch!(ProtocolState: [XdgPopup: XdgShellSurfaceUserData] => XdgShellState);

impl Dispatch<XdgPositioner, XdgPositionerUserData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        positioner: &XdgPositioner,
        request: xdg_positioner::Request,
        data: &XdgPositionerUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use xdg_positioner::Request::*;
        // Smithay computes anchor + offset + gravity and output constraints
        // in signed i32, including when it constructs the popup before new_popup.
        const LIMIT: i32 = i32::MAX / 8;
        let outside = |v| !(-LIMIT..=LIMIT).contains(&v);
        let invalid = match request {
            SetAnchorRect {
                x,
                y,
                width,
                height,
            } => [x, y, width, height].into_iter().any(outside),
            SetOffset { x, y } => outside(x) || outside(y),
            SetSize { width, height } => width > LIMIT || height > LIMIT,
            SetParentSize {
                parent_width,
                parent_height,
            } => parent_width < 0 || parent_height < 0,
            SetGravity {
                gravity: WEnum::Unknown(_),
            }
            | SetAnchor {
                anchor: WEnum::Unknown(_),
            } => true,
            _ => false,
        };
        if invalid {
            positioner.post_error(
                xdg_positioner::Error::InvalidInput,
                "invalid popup positioner",
            );
            return;
        }
        <XdgShellState as Dispatch<_, _, Self>>::request(
            state, client, positioner, request, data, display, init,
        );
    }
}

impl Dispatch<XdgSurface, XdgSurfaceUserData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        surface: &XdgSurface,
        request: xdg_surface::Request,
        data: &XdgSurfaceUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let xdg_surface::Request::SetWindowGeometry { width, height, .. } = request
            && (width <= 0 || height <= 0)
        {
            surface.post_error(
                xdg_surface::Error::InvalidSize,
                "non-positive window geometry",
            );
            return;
        }
        <XdgShellState as Dispatch<_, _, Self>>::request(
            state, client, surface, request, data, display, init,
        );
    }
}

impl Dispatch<XdgToplevel, XdgShellSurfaceUserData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        top: &XdgToplevel,
        request: xdg_toplevel::Request,
        data: &XdgShellSurfaceUserData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use xdg_toplevel::{Error, Request};
        match request {
            Request::SetMinSize { width, height } | Request::SetMaxSize { width, height }
                if width < 0 || height < 0 =>
            {
                top.post_error(Error::InvalidSize, "negative size limit");
            }
            Request::Resize {
                edges: WEnum::Unknown(_),
                ..
            } => {
                top.post_error(Error::InvalidResizeEdge, "invalid resize edge");
            }
            _ => <XdgShellState as Dispatch<_, _, Self>>::request(
                state, client, top, request, data, display, init,
            ),
        }
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        top: &XdgToplevel,
        data: &XdgShellSurfaceUserData,
    ) {
        <XdgShellState as Dispatch<_, _, Self>>::destroyed(state, client, top, data);
    }
}
