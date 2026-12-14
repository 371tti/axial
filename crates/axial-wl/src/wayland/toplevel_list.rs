use smithay::{
    delegate_foreign_toplevel_list,
    reexports::wayland_server::Resource,
    wayland::{
        compositor::with_states,
        foreign_toplevel_list::{ForeignToplevelListHandler, ForeignToplevelListState},
        shell::xdg::{ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use super::ProtocolState;

delegate_foreign_toplevel_list!(ProtocolState);

impl ForeignToplevelListHandler for ProtocolState {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.foreign_toplevel_list
    }
}

impl ProtocolState {
    pub(super) fn map_toplevel(&mut self, surface: &ToplevelSurface) {
        let key = surface.wl_surface().id();
        if self.foreign_toplevel_handles.contains_key(&key) {
            return;
        }
        let (title, app_id) = metadata(surface);
        let handle = self
            .foreign_toplevel_list
            .new_toplevel::<ProtocolState>(title, app_id);
        self.foreign_toplevel_handles.insert(key, handle);
    }

    pub(super) fn unmap_toplevel(&mut self, surface: &ToplevelSurface) {
        if let Some(handle) = self
            .foreign_toplevel_handles
            .remove(&surface.wl_surface().id())
        {
            self.foreign_toplevel_list.remove_toplevel(&handle);
        }
    }

    pub(super) fn update_toplevel(&mut self, surface: &ToplevelSurface) {
        let Some(handle) = self
            .foreign_toplevel_handles
            .get(&surface.wl_surface().id())
        else {
            return;
        };
        let (title, app_id) = metadata(surface);
        handle.send_title(&title);
        handle.send_app_id(&app_id);
        handle.send_done();
    }
}

fn metadata(surface: &ToplevelSurface) -> (String, String) {
    with_states(surface.wl_surface(), |states| {
        let attributes = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .unwrap()
            .lock()
            .unwrap();
        (
            attributes.title.clone().unwrap_or_default(),
            attributes.app_id.clone().unwrap_or_default(),
        )
    })
}
