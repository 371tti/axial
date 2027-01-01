//! The buffer lifetime check belongs to the live icon, not the committed copy.
//! Smithay 0.7.0 leaves a stale SHM destruction hook after icon.destroy.
use super::ProtocolState;
use smithay::{
    reexports::{
        wayland_protocols::xdg::toplevel_icon::v1::server::{
            xdg_toplevel_icon_manager_v1::{self as manager, XdgToplevelIconManagerV1 as Manager},
            xdg_toplevel_icon_v1::{self as icon, XdgToplevelIconV1 as Icon},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            backend::{ClientId, ObjectId},
            protocol::wl_buffer::WlBuffer,
        },
    },
    wayland::{
        compositor::{Cacheable, with_states},
        shm::with_buffer_contents,
    },
};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
struct Image {
    name: Option<String>,
    buffers: HashMap<(i32, i32), WlBuffer>,
}

#[derive(Clone, Default)]
pub struct ToplevelIcon(Arc<Image>);

impl ToplevelIcon {
    pub fn name(&self) -> Option<&str> {
        self.0.name.as_deref()
    }

    pub fn buffers(&self) -> &HashMap<(i32, i32), WlBuffer> {
        &self.0.buffers
    }
}

impl Cacheable for ToplevelIcon {
    fn commit(&mut self, _: &DisplayHandle) -> Self {
        self.clone()
    }

    fn merge_into(self, current: &mut Self, _: &DisplayHandle) {
        *current = self;
    }
}

#[derive(Default)]
struct LiveIcon {
    image: ToplevelIcon,
    assigned: bool,
}

#[derive(Default)]
pub(crate) struct Icons {
    live: HashMap<ObjectId, LiveIcon>,
    // One entry per (size, scale). A buffer can belong to several icons.
    users: HashMap<ObjectId, Vec<Icon>>,
}

impl Icons {
    fn unlink(&mut self, icon: &Icon, buffer: &WlBuffer) {
        let Some(users) = self.users.get_mut(&buffer.id()) else {
            return; // Already destroyed during client teardown.
        };
        users.swap_remove(
            users
                .iter()
                .position(|i| i == icon)
                .expect("detached icon is missing from its buffer's user list"),
        );
        if users.is_empty() {
            self.users.remove(&buffer.id());
        }
    }

    pub(crate) fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
        if let Some(users) = self.users.remove(&buffer.id()) {
            users[0].post_error(icon::Error::NoBuffer, "buffer destroyed before its icon");
        }
    }
}

pub(crate) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Manager, _>(1, ());
}

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, ()).done();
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
        match req {
            manager::Request::CreateIcon { id } => {
                let icon = init.init(id, ());
                state.icons.live.insert(icon.id(), LiveIcon::default());
            }
            manager::Request::SetIcon { toplevel, icon } => {
                let image = icon
                    .map(|icon| {
                        let live = state
                            .icons
                            .live
                            .get_mut(&icon.id())
                            .expect("set_icon refers to an unregistered toplevel icon");
                        live.assigned = true;
                        live.image.clone()
                    })
                    .unwrap_or_default();
                let top = state
                    .shell
                    .get_toplevel(&toplevel)
                    .expect("set_icon refers to a toplevel unknown to the XDG shell");
                with_states(top.wl_surface(), |states| {
                    *states.cached_state.get::<ToplevelIcon>().pending() = image;
                });
            }
            manager::Request::Destroy => (),
            _ => unreachable!("unhandled xdg_toplevel_icon_manager_v1 request"),
        }
    }
}

impl Dispatch<Icon, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        icon: &Icon,
        req: icon::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(req, icon::Request::Destroy) {
            return;
        }
        let live = state
            .icons
            .live
            .get_mut(&icon.id())
            .expect("icon update targets an unregistered toplevel icon");
        if live.assigned {
            icon.post_error(
                icon::Error::Immutable,
                "icon already assigned to a toplevel",
            );
            return;
        }
        let image = Arc::get_mut(&mut live.image.0)
            .expect("unassigned toplevel icon image is already shared");
        match req {
            icon::Request::SetName { icon_name } => image.name = Some(icon_name),
            icon::Request::AddBuffer { buffer, scale } => {
                let Ok((w, h)) =
                    with_buffer_contents(&buffer, |_, _, data| (data.width, data.height))
                else {
                    return icon.post_error(icon::Error::InvalidBuffer, "expected a wl_shm buffer");
                };
                if w != h {
                    return icon.post_error(icon::Error::InvalidBuffer, "expected a square buffer");
                }
                let old = image.buffers.insert((w, scale), buffer.clone());
                if let Some(old) = old {
                    state.icons.unlink(icon, &old);
                }
                state
                    .icons
                    .users
                    .entry(buffer.id())
                    .or_default()
                    .push(icon.clone());
            }
            _ => unreachable!("unhandled xdg_toplevel_icon_v1 request"),
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, icon: &Icon, _: &()) {
        let live = state
            .icons
            .live
            .remove(&icon.id())
            .expect("destroyed toplevel icon was absent from the live icon map");
        for buffer in live.image.buffers().values() {
            state.icons.unlink(icon, buffer);
        }
    }
}
