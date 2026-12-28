//! A mapped window has one Wayland root, regardless of its shell protocol.
use super::{WaylandControl, WlSurface, xwm};
use smithay::{
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::State,
        wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1::State as Flag,
        wayland_server::{DisplayHandle, Resource},
    },
    wayland::{
        compositor::with_states,
        shell::xdg::{ToplevelSurface, XdgToplevelSurfaceData, XdgToplevelSurfaceRoleAttributes},
    },
    xwayland::X11Surface,
};
use std::{error::Error, rc::Rc};

// Retain the root of this mapping even after Xwayland releases the association.
#[derive(Clone, Debug)]
pub enum Toplevel {
    Wayland(ToplevelSurface),
    X11(WlSurface, Rc<X11Surface>),
}

impl From<ToplevelSurface> for Toplevel {
    fn from(top: ToplevelSurface) -> Self {
        Self::Wayland(top)
    }
}

impl Toplevel {
    pub fn wl_surface(&self) -> &WlSurface {
        match self {
            Self::Wayland(t) => t.wl_surface(),
            Self::X11(root, _) => root,
        }
    }

    pub fn pid(&self, display: &DisplayHandle) -> Option<u32> {
        match self {
            Self::Wayland(t) => t
                .wl_surface()
                .client()?
                .get_credentials(display)
                .ok()
                .map(|c| c.pid as u32),
            Self::X11(_, x) => xwm::client_pid(x),
        }
    }

    pub(super) fn flags(&self) -> [bool; 3] {
        match self {
            Self::Wayland(top) => top.with_committed_state(|state| {
                let flags = &state
                    .expect("mapped toplevel acknowledged configure")
                    .states;
                [
                    flags.contains(State::Maximized),
                    false,
                    flags.contains(State::Activated),
                ]
            }),
            Self::X11(_, x) => [x.is_maximized(), x.is_hidden(), x.is_activated()],
        }
    }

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
        self.with_xdg_attributes(|attributes| {
            (
                attributes.title.clone().unwrap_or_default(),
                attributes.app_id.clone().unwrap_or_default(),
            )
        })
    }

    /// Use the exact application identity for rules, even if a display label
    /// would fall back to the X11 instance. Avoid copying Wayland window titles.
    pub fn with_app_id<T>(&self, read: impl FnOnce(&str) -> T) -> T {
        match self {
            Self::X11(_, x) => read(&x.class()),
            Self::Wayland(_) => {
                self.with_xdg_attributes(|a| read(a.app_id.as_deref().unwrap_or_default()))
            }
        }
    }

    fn with_xdg_attributes<T>(
        &self,
        read: impl FnOnce(&XdgToplevelSurfaceRoleAttributes) -> T,
    ) -> T {
        with_states(self.wl_surface(), |states| {
            let attributes = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .expect("toplevel has compositor state")
                .lock()
                .expect("XDG toplevel state lock is not poisoned");
            read(&attributes)
        })
    }
}

impl WaylandControl {
    pub fn configure(
        &mut self,
        surface: &Toplevel,
        size: Option<[u32; 2]>,
        maximized: Option<bool>,
        fullscreen: Option<bool>,
        resizing: Option<bool>,
    ) -> Result<(), Box<dyn Error>> {
        let size = size
            .map(|[width, height]| {
                if width == 0 || height == 0 {
                    return Err(Box::<dyn Error>::from(
                        "configured window extent must be nonzero",
                    ));
                }
                Ok((i32::try_from(width)?, i32::try_from(height)?).into())
            })
            .transpose()?;
        if let Some(value) = maximized {
            self.set_flag(surface, Flag::Maximized, value);
        }
        let surface = match surface {
            Toplevel::X11(_, x) => {
                if let Some(server) = &self.state.x11 {
                    server.configure(x, size, maximized, fullscreen);
                }
                return Ok(());
            }
            Toplevel::Wayland(top) => top,
        };
        surface.with_pending_state(|state| {
            state.size = size;
            for (flag, enabled) in [
                (State::Maximized, maximized),
                (State::Fullscreen, fullscreen),
                (State::Resizing, resizing),
            ] {
                match enabled {
                    Some(true) => {
                        state.states.set(flag);
                    }
                    Some(false) => {
                        state.states.unset(flag);
                    }
                    None => {}
                }
            }
        });
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
        Ok(())
    }

    pub fn activate(&mut self, surface: &Toplevel, active: bool) {
        self.set_flag(surface, Flag::Activated, active);
        let surface = match surface {
            Toplevel::X11(root, x) => {
                if let Some(server) = &mut self.state.x11 {
                    server.activate(root, x, active);
                }
                return;
            }
            Toplevel::Wayland(top) => top,
        };
        surface.with_pending_state(|state| {
            if active {
                state.states.set(State::Activated);
            } else {
                state.states.unset(State::Activated);
            }
        });
        if surface.is_initial_configure_sent() {
            surface.send_pending_configure();
        }
    }

    pub fn set_minimized(&mut self, surface: &Toplevel, value: bool) {
        self.set_flag(surface, Flag::Minimized, value);
        if let Toplevel::X11(_, x) = surface {
            xwm::report(x.set_hidden(value));
        }
    }

    pub fn close(&mut self, surface: &Toplevel) {
        match surface {
            Toplevel::Wayland(top) => top.send_close(),
            Toplevel::X11(_, x) => xwm::report(x.close()),
        }
    }
}
