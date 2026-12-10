use smithay::{
    delegate_compositor,
    reexports::wayland_server::{Client, protocol::wl_surface::WlSurface},
    wayland::compositor::{CompositorClientState, CompositorHandler, CompositorState},
};

use crate::state::{App, ClientState};

impl CompositorHandler for App {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }
    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("Axial client state")
            .compositor_state
    }
    fn commit(&mut self, surface: &WlSurface) {
        App::commit(self, surface);
    }
}

delegate_compositor!(App);
