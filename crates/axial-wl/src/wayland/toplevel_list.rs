use smithay::{
    reexports::wayland_server::Resource,
    wayland::{
        compositor::with_states,
        foreign_toplevel_list::{ForeignToplevelListHandler, ForeignToplevelListState},
        shell::xdg::XdgToplevelSurfaceData,
    },
};

use super::{ProtocolState, Toplevel, WlSurface};

impl ForeignToplevelListHandler for ProtocolState {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.foreign_toplevel_list
    }
}

impl ProtocolState {
    pub(super) fn map_toplevel(&mut self, surface: &Toplevel) {
        let key = surface.wl_surface().id();
        if self.foreign_toplevel_handles.contains_key(&key) {
            return;
        }
        let (title, app_id) = surface.metadata();
        let handle = self
            .foreign_toplevel_list
            .new_toplevel::<ProtocolState>(title, app_id);
        use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;
        let flags = match surface {
            Toplevel::Wayland(top) => {
                let states = top.with_committed_state(|state| {
                    state
                        .expect("mapped toplevel acknowledged configure")
                        .states
                        .clone()
                });
                [
                    states.contains(State::Maximized),
                    false,
                    states.contains(State::Activated),
                ]
            }
            Toplevel::X11(_, x) => [x.is_maximized(), x.is_hidden(), x.is_activated()],
        };
        let mut mapped = Mapped {
            surface: surface.wl_surface().clone(),
            list: handle,
            flags,
            handles: Vec::new(),
            outputs: Vec::new(),
        };
        for manager in &self.managers {
            mapped.announce(manager, &self.display);
        }
        self.foreign_toplevel_handles.insert(key, mapped);
    }

    pub(super) fn unmap_toplevel(&mut self, surface: &WlSurface) {
        if let Some(handle) = self.foreign_toplevel_handles.remove(&surface.id()) {
            if let Some(&id) = handle.list.user_data().get::<u64>() {
                self.stop_source(super::CaptureSource::Window(id));
            }
            self.foreign_toplevel_list.remove_toplevel(&handle.list);
            for resource in handle.handles {
                resource.closed();
            }
        }
    }

    pub(super) fn update_toplevel(&mut self, surface: &Toplevel) {
        let Some(handle) = self
            .foreign_toplevel_handles
            .get(&surface.wl_surface().id())
        else {
            return;
        };
        let (title, app_id) = surface.metadata();
        handle.list.send_title(&title);
        handle.list.send_app_id(&app_id);
        handle.list.send_done();
        for resource in &handle.handles {
            resource.title(title.clone());
            resource.app_id(app_id.clone());
            resource.done();
        }
    }
}

impl Toplevel {
    pub fn metadata(&self) -> (String, String) {
        if let Toplevel::X11(_, x) = self {
            let class = x.class();
            let app_id = if class.is_empty() {
                x.instance()
            } else {
                class
            };
            return (x.title(), app_id);
        }
        with_states(self.wl_surface(), |states| {
            let attributes = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .expect("toplevel has compositor state")
                .lock()
                .expect("XDG toplevel state lock is not poisoned");
            (
                attributes.title.clone().unwrap_or_default(),
                attributes.app_id.clone().unwrap_or_default(),
            )
        })
    }
}

use super::{ForeignToplevelHandle, OutputHandler, ToplevelRequest, WaylandControl, WlEvent, wl_output};
use smithay::{
    input::Seat,
    output::Output,
    reexports::{
        wayland_protocols_wlr::foreign_toplevel::v1::server::{
            zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
            zwlr_foreign_toplevel_manager_v1::Request as ManagerRequest,
        },
        wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, backend::{ClientId,ObjectId}},
    },
};
pub(super) use smithay::reexports::wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1 as Manager;

pub(super) struct Mapped {
    surface: WlSurface,
    pub(super) list: ForeignToplevelHandle,
    flags: [bool; 3],
    handles: Vec<Handle>,
    outputs: Vec<Output>,
}

impl OutputHandler for ProtocolState {
    fn output_bound(&mut self, output: Output, resource: wl_output::WlOutput) {
        self.workspace_enter_output(&output, &resource);
        // A viewport may have submitted a frame before the shell binds its output.
        for top in self.foreign_toplevel_handles.values() {
            if top.outputs.contains(&output) {
                for handle in &top.handles {
                    if handle.id().same_client_as(&resource.id()) {
                        handle.output_enter(&resource);
                        handle.done();
                    }
                }
            }
        }
    }
}

impl Mapped {
    fn announce(&mut self, manager: &Manager, display: &DisplayHandle) {
        let Some(client) = manager.client() else {
            return;
        };
        let Ok(resource) =
            client.create_resource::<Handle, _, ProtocolState>(display, 1, self.surface.id())
        else {
            return;
        };
        manager.toplevel(&resource);
        resource.title(self.list.title());
        resource.app_id(self.list.app_id());
        for output in &self.outputs {
            for monitor in output.client_outputs(&client) {
                resource.output_enter(&monitor);
            }
        }
        self.send_state(&resource);
        self.handles.push(resource);
    }

    pub(super) fn output_changed(&mut self, output: &Output, entered: bool) {
        if entered {
            self.outputs.push(output.clone());
        } else {
            self.outputs.retain(|o| o != output);
        }
        for handle in &self.handles {
            let Some(client) = handle.client() else {
                continue;
            };
            for monitor in output.client_outputs(&client) {
                if entered {
                    handle.output_enter(&monitor);
                } else {
                    handle.output_leave(&monitor);
                }
            }
            handle.done();
        }
    }

    fn send_state(&self, resource: &Handle) {
        let flags = self
            .flags
            .iter()
            .enumerate()
            .filter(|(_, set)| **set)
            .flat_map(|(i, _)| (i as u32).to_ne_bytes())
            .collect();
        resource.state(flags);
        resource.done();
    }
}

impl WaylandControl {
    fn set_flag(&mut self, surface: &Toplevel, flag: handle::State, value: bool) {
        if let Some(mapped) = self
            .state
            .foreign_toplevel_handles
            .get_mut(&surface.wl_surface().id())
            && mapped.flags[flag as usize] != value
        {
            mapped.flags[flag as usize] = value;
            for resource in &mapped.handles {
                mapped.send_state(resource);
            }
        }
    }

    pub fn set_minimized(&mut self, surface: &Toplevel, value: bool) {
        self.set_flag(surface, handle::State::Minimized, value);
        if let Toplevel::X11(_, x) = surface
            && let Err(e) = x.set_hidden(value)
        {
            eprintln!("axial: setting X window state: {e}");
        }
    }
    pub(super) fn set_maximized(&mut self, surface: &Toplevel, value: bool) {
        self.set_flag(surface, handle::State::Maximized, value);
    }
    pub(super) fn set_activated(&mut self, surface: &Toplevel, value: bool) {
        self.set_flag(surface, handle::State::Activated, value);
    }
}

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn can_view(client: Client, _: &()) -> bool {
        super::is_shell(&client)
    }
    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        _: &Client,
        id: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        let manager = init.init(id, ());
        for mapped in state.foreign_toplevel_handles.values_mut() {
            mapped.announce(&manager, display);
        }
        state.managers.push(manager);
    }
}

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        manager: &Manager,
        request: ManagerRequest,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let ManagerRequest::Stop = request {
            state.managers.retain(|m| m != manager);
            manager.finished();
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, manager: &Manager, _: &()) {
        state.managers.retain(|m| m != manager);
    }
}

impl Dispatch<Handle, ObjectId> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        resource: &Handle,
        request: handle::Request,
        key: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use handle::Request::*;
        let Some(mapped) = state.foreign_toplevel_handles.get(key) else {
            return;
        };
        // An unmapped surface can be mapped again with a new handle.
        if !mapped.handles.contains(resource) {
            return;
        }
        let op = match request {
            Activate { seat } => {
                let Some(seat) = Seat::from_resource(&seat) else {
                    return;
                };
                let surface = mapped.surface.clone();
                let source = state.shell_activation_seat(client, seat);
                state.launch_hints.remove(&source);
                state
                    .events
                    .push_back(WlEvent::ActivationRequested(source.name().into(), surface));
                return;
            }
            SetMaximized => ToplevelRequest::Maximized(true),
            UnsetMaximized => ToplevelRequest::Maximized(false),
            SetMinimized => ToplevelRequest::Minimized(true),
            UnsetMinimized => ToplevelRequest::Minimized(false),
            Close => ToplevelRequest::Close,
            SetRectangle { width, height, .. } if width < 0 || height < 0 => {
                resource.post_error(handle::Error::InvalidRectangle, "negative rectangle size");
                return;
            }
            _ => return,
        };
        state
            .events
            .push_back(WlEvent::ToplevelRequest(mapped.surface.clone(), op));
    }
    fn destroyed(state: &mut Self, _: ClientId, resource: &Handle, key: &ObjectId) {
        if let Some(mapped) = state.foreign_toplevel_handles.get_mut(key) {
            mapped.handles.retain(|h| h != resource);
        }
    }
}
