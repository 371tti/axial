use anyhow::{Context, Result, bail, ensure};
use wayland_client::{
    Connection, Proxy,
    backend::{Backend, ObjectId},
    delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat::WlSeat, wl_surface::WlSurface},
};
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1 as Manager,
    zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1 as Inhibitor,
};
use winit::{
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
    window::Window,
};
use x11_dl::xlib;

pub enum Grab {
    Wayland(Connection, Vec<Inhibitor>),
    X11(Box<xlib::Xlib>, *mut xlib::Display),
}

impl Grab {
    // Viewer drops this guard before its winit window and display.
    pub fn new(window: &Window) -> Result<Self> {
        match (
            window.display_handle()?.as_raw(),
            window.window_handle()?.as_raw(),
        ) {
            (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) => {
                let backend = unsafe { Backend::from_foreign_display(d.display.as_ptr().cast()) };
                let conn = Connection::from_backend(backend);
                let id = unsafe {
                    ObjectId::from_ptr(WlSurface::interface(), w.surface.as_ptr().cast())?
                };
                let surface = WlSurface::from_id(&conn, id)?;
                let (globals, queue) = registry_queue_init::<State>(&conn)?;
                let q = queue.handle();
                let manager: Manager = globals.bind(&q, 1..=1, ())?;
                let mut inhibitors = Vec::new();
                for g in globals.contents().clone_list() {
                    if g.interface == "wl_seat" {
                        let seat: WlSeat =
                            globals.registry().bind(g.name, g.version.min(5), &q, ());
                        inhibitors.push(manager.inhibit_shortcuts(&surface, &seat, &q, ()));
                        if seat.version() >= 5 {
                            seat.release();
                        }
                    }
                }
                manager.destroy();
                conn.flush()?;
                Ok(Self::Wayland(conn, inhibitors))
            }
            (RawDisplayHandle::Xlib(d), RawWindowHandle::Xlib(w)) => {
                let display = d.display.context("missing X11 display")?.as_ptr().cast();
                let api = Box::new(xlib::Xlib::open()?);
                let status = unsafe {
                    (api.XGrabKeyboard)(
                        display,
                        w.window,
                        0,
                        xlib::GrabModeAsync,
                        xlib::GrabModeAsync,
                        xlib::CurrentTime,
                    )
                };
                ensure!(
                    status == xlib::GrabSuccess,
                    "XGrabKeyboard returned {status}"
                );
                Ok(Self::X11(api, display))
            }
            _ => bail!("unsupported window system"),
        }
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        match self {
            Self::Wayland(conn, inhibitors) => {
                for inhibitor in inhibitors {
                    inhibitor.destroy();
                }
                let _ = conn.flush();
            }
            Self::X11(api, display) => unsafe {
                (api.XUngrabKeyboard)(*display, xlib::CurrentTime);
                (api.XFlush)(*display);
            },
        }
    }
}

struct State;
delegate_noop!(State: ignore Manager);
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore Inhibitor);
impl wayland_client::Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &wayland_client::QueueHandle<Self>,
    ) {
    }
}
