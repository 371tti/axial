//! The only simulated step here is confirmation of a page flip. The client
//! talks to a real private Wayland socket and pixels come back from Vulkan.
use std::{
    collections::{HashMap, HashSet},
    io::{self, Write},
    os::{
        fd::AsFd,
        unix::{fs::FileExt, net::UnixStream},
    },
};

use axial_renderer::{Composition, Content, DrawItem, RenderTargetId};
use axial_wl::OutputMode;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_region,
        wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
    },
};
use wayland_protocols::wp::pointer_constraints::zv1::client::{
    zwp_locked_pointer_v1::ZwpLockedPointerV1,
    zwp_pointer_constraints_v1::{Lifetime, ZwpPointerConstraintsV1},
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_hold_v1::{self as hold, ZwpPointerGestureHoldV1},
    zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
};
use wayland_protocols::wp::pointer_warp::v1::client::wp_pointer_warp_v1::WpPointerWarpV1;
use wayland_protocols::wp::presentation_time::client::{
    wp_presentation::WpPresentation,
    wp_presentation_feedback::{self as feedback, WpPresentationFeedback},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    zxdg_toplevel_decoration_v1::{self as deco, ZxdgToplevelDecorationV1},
};
use wayland_protocols::xdg::shell::client::{
    xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base,
};
use wayland_protocols::{
    ext::background_effect::v1::client::{
        ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
        ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
    },
    wp::{
        alpha_modifier::v1::client::{
            wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1,
            wp_alpha_modifier_v1::WpAlphaModifierV1,
        },
        single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
    },
};
use wayland_protocols::{
    wp::{
        cursor_shape::v1::client::{
            wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
            wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        },
        relative_pointer::zv1::client::{
            zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
            zwp_relative_pointer_v1::{self as relative, ZwpRelativePointerV1},
        },
    },
    xdg::activation::v1::client::{
        xdg_activation_token_v1::{self as token, XdgActivationTokenV1},
        xdg_activation_v1::XdgActivationV1,
    },
};

use super::*;
use crate::{Layout, LayoutItem};
use axial_core::{
    BezierSample, Camera, Corners, Decoration, Outline, ShaderId, WindowPlacement, WindowTransition,
};

#[derive(Default)]
pub(super) struct FixedLayout {
    closed: Option<crate::WindowSnapshot>,
    activations: usize,
    relative_motion: Option<[f64; 2]>,
}

impl WindowManager<crate::Snapshot> for FixedLayout {
    fn grid(&self) -> [u32; 2] {
        unreachable!()
    }
    fn placements(&self) -> impl Iterator<Item = (WindowId, axial_management::Rect, bool)> {
        std::iter::empty()
    }
    fn management_state(&self, _: &impl axial_wm::DesktopView) -> axial_management::State {
        unreachable!()
    }
    fn apply_plan(
        &mut self,
        _: &impl axial_wm::DesktopView,
        _: &axial_management::Plan,
    ) -> std::result::Result<WmResponse, String> {
        unreachable!()
    }
    fn add_seat(&mut self) {}
    fn set_viewport(&mut self, _: usize, _: axial_management::Rect) {}
    fn zoom_viewport(&mut self, _: usize, _: f64) {
        unreachable!()
    }
    fn remove_viewport(&mut self, _: usize) {
        unreachable!()
    }
    fn viewport(&self, _: usize) -> axial_management::Rect {
        unreachable!()
    }
    fn camera(&self, _: usize) -> Camera {
        unreachable!()
    }
    fn render_camera(&self, _: usize, _: Instant, _: Camera, _: [u32; 2]) -> (Camera, bool) {
        (Camera::default(), false)
    }
    fn can_switch_viewport(&self, _: usize) -> bool {
        false
    }

    fn update(
        &mut self,
        desktop: &impl axial_wm::DesktopView<Snapshot = crate::Snapshot>,
        event: Event,
    ) -> WmResponse {
        if let Event::WindowUnmapped(id) = event {
            self.closed = desktop.take_window_snapshot(id);
        }
        let mut response = WmResponse::default();
        if matches!(event, Event::WindowActivateRequested(_)) {
            self.activations += 1;
        }
        if let Event::PointerMotion {
            delta: Some(delta), ..
        } = event
        {
            self.relative_motion = Some(delta);
            response.input = InputDisposition::Consume;
        }
        response
    }

    fn layout(
        &self,
        desktop: &impl axial_wm::DesktopView<Snapshot = crate::Snapshot>,
        _: Instant,
    ) -> Layout {
        const X: i64 = 1 << 60;
        let camera = Camera {
            origin: [X, -X],
            fractional_offset: [0.5, 0.75],
            scale: 2.,
        };
        Layout {
            normal: camera,
            overview: false,
            overview_border: Outline {
                decoration: Decoration::solid([0.; 4]),
                shader: ShaderId::DEFAULT,
            },
            background: None,
            camera,
            render_camera: camera,
            items: desktop
                .mapped_windows()
                .map(|(window, geometry)| {
                    let size = geometry.size();
                    LayoutItem::Window(WindowPlacement {
                        geometry,
                        window,
                        accepts_input: true,
                        scale_to_fit: true,
                        outline: None,
                        corners: Default::default(),
                        origin: [X + 4, -X - 3],
                        fractional_offset: [0., 0.75],
                        size: size.map(|n| f64::from(n) * 2.),
                        transition: None,
                        effect: Default::default(),
                    })
                })
                .collect(),
            next_frame: false,
        }
    }
}

#[derive(Default)]
struct Client {
    lock_confirmed: bool,
    text: Vec<(Option<String>, u32)>,
    ime_serial: u32,
    keymap: Option<(std::os::fd::OwnedFd, u32)>,
    finished_modes: usize,
    workspace_outputs: Vec<bool>,
    output_geometry: Option<(wl_output::Subpixel, wl_output::Transform)>,
    preferred_scales: Vec<(u32, i32)>,
    preferred_transforms: Vec<(u32, wl_output::Transform)>,
    primary_outputs: Vec<String>,
    finished_heads: usize,
    heads: Vec<output_management::Head>,
    output_serial: u32,
    globals: HashMap<String, u32>,
    removed_globals: Vec<u32>,
    configured: bool,
    popup_position: Option<[i32; 2]>,
    decoration: Option<deco::Mode>,
    releases: usize,
    release_callbacks: Vec<u32>,
    copies: Vec<bool>,
    frames: Vec<u32>,
    feedback: Vec<(u32, Option<(u32, u32)>)>,
    last_refresh_ns: u32,
    synced: bool,
    kde_idle: Vec<bool>,
    num_lock: Vec<bool>,
    idle_events: Vec<(bool, bool)>,
    key_serial: Option<u32>,
    repeat: Option<(i32, i32)>,
    keys: Vec<(u32, wl_keyboard::KeyState)>,
    seats: Vec<u32>,
    key_devices: Vec<u32>,
    key_events: Vec<(u32, &'static str)>,
    button_states: Vec<bool>,
    button_serial: u32,
    drag_target: Option<wl_surface::WlSurface>,
    drag_ends: Vec<&'static str>,
    axis_times: Vec<u32>,
    pointer_enter: Option<u32>,
    holds: Vec<hold::Event>,
    token: Option<String>,
    foreign_handle: Option<String>,
    revoked: usize,
    relative: Vec<[f64; 4]>,
    pointer_frames: usize,
}

// Most client objects have no per-object data or child creation hooks.
macro_rules! client_event {
    ($proxy:ty, |$state:tt, $object:tt, $event:tt| $body:block $(,)?) => {
        impl Dispatch<$proxy, ()> for Client {
            fn event(
                $state: &mut Self,
                $object: &$proxy,
                $event: <$proxy as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) $body
        }
    };
}

delegate_noop!(Client: ignore ZxdgDecorationManagerV1);
client_event!(ZxdgToplevelDecorationV1, |s, _, e| {
    if let deco::Event::Configure { mode } = e {
        assert!(!s.configured);
        s.decoration = Some(mode.into_result().expect("valid XDG decoration mode"));
    }
});
delegate_noop!(Client: ignore XdgActivationV1);
delegate_noop!(Client: ignore WpCursorShapeManagerV1);
delegate_noop!(Client: ignore WpCursorShapeDeviceV1);
delegate_noop!(Client: ignore ZwpRelativePointerManagerV1);
client_event!(XdgActivationTokenV1, |s, _, e| {
    if let token::Event::Done { token } = e {
        s.token = Some(token);
    }
});
client_event!(ZwpRelativePointerV1, |s, _, e| {
    if let relative::Event::RelativeMotion {
        dx,
        dy,
        dx_unaccel,
        dy_unaccel,
        ..
    } = e
    {
        s.relative.push([dx, dy, dx_unaccel, dy_unaccel]);
    }
});

delegate_noop!(Client: ignore WpAlphaModifierV1);
delegate_noop!(Client: ignore WpAlphaModifierSurfaceV1);
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};
delegate_noop!(Client: ignore OrgKdeKwinBlurManager);
delegate_noop!(Client: ignore OrgKdeKwinBlur);
delegate_noop!(Client: ignore ExtBackgroundEffectManagerV1);
delegate_noop!(Client: ignore ExtBackgroundEffectSurfaceV1);
delegate_noop!(Client: ignore WpSinglePixelBufferManagerV1);
delegate_noop!(Client: ignore WpViewporter);
delegate_noop!(Client: ignore WpViewport);
delegate_noop!(Client: ignore wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1);
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1 as layer_surface;
client_event!(layer_surface::ZwlrLayerSurfaceV1, |_, layer, event| {
    if let layer_surface::Event::Configure { serial, .. } = event {
        layer.ack_configure(serial);
    }
});
delegate_noop!(Client: ignore wayland_client::protocol::wl_fixes::WlFixes);
delegate_noop!(Client: ignore wl_compositor::WlCompositor);
delegate_noop!(Client: ignore wl_region::WlRegion);
delegate_noop!(Client: ignore wl_seat::WlSeat);
delegate_noop!(Client: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Client: ignore wl_subsurface::WlSubsurface);
delegate_noop!(Client: ignore wl_shm::WlShm);
delegate_noop!(Client: ignore wl_shm_pool::WlShmPool);
client_event!(wl_surface::WlSurface, |s, surface, event| {
    let id = surface.id().protocol_id();
    match event {
        wl_surface::Event::PreferredBufferScale { factor } => s.preferred_scales.push((id, factor)),
        wl_surface::Event::PreferredBufferTransform { transform } => s
            .preferred_transforms
            .push((id, transform.into_result().expect("valid buffer transform"))),
        _ => {}
    }
});
delegate_noop!(Client: ignore xdg_wm_base::XdgWmBase);
delegate_noop!(Client: ignore xdg_toplevel::XdgToplevel);
client_event!(xdg_popup::XdgPopup, |s, _, e| {
    if let xdg_popup::Event::Configure { x, y, .. } = e {
        s.popup_position = Some([x, y]);
    }
});
delegate_noop!(Client: ignore xdg_positioner::XdgPositioner);

delegate_noop!(Client: ignore ZwpPointerConstraintsV1);
delegate_noop!(Client: ignore ZwpLockedPointerV1);
delegate_noop!(Client: ignore WpPointerWarpV1);
delegate_noop!(Client: ignore ZwpPointerGesturesV1);
client_event!(ZwpPointerGestureHoldV1, |s, _, e| {
    s.holds.push(e);
});

client_event!(wl_pointer::WlPointer, |s, _, e| {
    match e {
        wl_pointer::Event::Enter { serial, .. } => s.pointer_enter = Some(serial),
        wl_pointer::Event::Leave { .. } => s.pointer_enter = None,
        wl_pointer::Event::Button { serial, state, .. } => {
            s.button_serial = serial;
            s.button_states.push(
                state.into_result().expect("valid pointer button state")
                    == wl_pointer::ButtonState::Pressed,
            );
        }
        wl_pointer::Event::Frame => s.pointer_frames += 1,
        wl_pointer::Event::Axis { time, .. } => s.axis_times.push(time),
        _ => {}
    }
});

client_event!(wl_keyboard::WlKeyboard, |s, device, e| {
    match e {
        wl_keyboard::Event::Enter { .. } => s.key_events.push((device.id().protocol_id(), "enter")),
        wl_keyboard::Event::Leave { .. } => s.key_events.push((device.id().protocol_id(), "leave")),
        wl_keyboard::Event::Modifiers { .. } => {
            s.key_events.push((device.id().protocol_id(), "modifiers"))
        }
        wl_keyboard::Event::Keymap { fd, size, .. } => s.keymap = Some((fd, size)),
        wl_keyboard::Event::RepeatInfo { rate, delay } => s.repeat = Some((rate, delay)),
        wl_keyboard::Event::Key {
            serial, key, state, ..
        } => {
            s.key_serial = Some(serial);
            s.key_events.push((device.id().protocol_id(), "key"));
            s.key_devices.push(device.id().protocol_id());
            s.keys.push((
                key,
                state.into_result().expect("server sends a valid key state"),
            ));
        }
        _ => {}
    }
});

client_event!(wl_registry::WlRegistry, |s, _, e| {
    if let wl_registry::Event::Global {
        name, interface, ..
    } = e
    {
        if interface == "wl_seat" {
            s.seats.push(name);
        }
        s.globals.insert(interface, name);
    } else if let wl_registry::Event::GlobalRemove { name } = e {
        s.removed_globals.push(name);
    }
});

client_event!(xdg_surface::XdgSurface, |s, surface, e| {
    if let xdg_surface::Event::Configure { serial } = e {
        surface.ack_configure(serial);
        s.configured = true;
    }
});

client_event!(wl_buffer::WlBuffer, |s, _, e| {
    if let wl_buffer::Event::Release = e {
        s.releases += 1;
    }
});

delegate_noop!(Client: ignore WpPresentation);
impl Dispatch<WpPresentationFeedback, u32> for Client {
    fn event(
        s: &mut Self,
        _: &WpPresentationFeedback,
        e: feedback::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            feedback::Event::Discarded => s.feedback.push((*id, None)),
            feedback::Event::Presented {
                tv_nsec,
                seq_lo,
                refresh,
                ..
            } => {
                s.last_refresh_ns = refresh;
                s.feedback.push((*id, Some((tv_nsec, seq_lo))));
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u32> for Client {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        e: wl_callback::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = e {
            if *id == 0 {
                s.synced = true;
            } else {
                s.frames.push(*id);
            }
        }
    }
}

const MODE: OutputMode = OutputMode::new(96, 64, 60_000);

fn test_server(name: &str) -> Result<WaylandControl> {
    WaylandControl::new(name, MODE, &Default::default(), Default::default(), "seat0")
}

fn visible_surface(surface: &WlSurface) -> axial_wl::FrameSurfaces {
    axial_wl::FrameSurfaces {
        normal: HashSet::from([surface.clone()]),
        ..Default::default()
    }
}

// One connection and one queue for the registry and every object bound through it.
struct Peer {
    conn: Connection,
    queue: wayland_client::EventQueue<Client>,
    registry: wl_registry::WlRegistry,
    events: Client,
}

impl Peer {
    fn connect(server: &mut WaylandControl, role: Option<axial_wl::ClientRole>) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("wayland");
        let socket = ListeningSocket::bind_absolute(path.clone())?;
        let stream = UnixStream::connect(path)?;
        server.accept(&socket, |pid| {
            assert_eq!(pid, std::process::id());
            role
        })?;
        Self::from_socket(server, stream)
    }

    fn from_socket(server: &mut WaylandControl, stream: UnixStream) -> Result<Self> {
        let conn = Connection::from_socket(stream)?;
        let queue = conn.new_event_queue::<Client>();
        let registry = conn.display().get_registry(&queue.handle(), ());
        let mut peer = Self {
            conn,
            queue,
            registry,
            events: Client::default(),
        };
        peer.sync(server)?;
        Ok(peer)
    }

    fn bind<I: Proxy + 'static>(&self, version: u32) -> I
    where
        Client: Dispatch<I, ()>,
    {
        let name = self.events.globals[I::interface().name];
        self.registry.bind(name, version, &self.queue.handle(), ())
    }

    fn commit_surface(
        &mut self,
        server: &mut WaylandControl,
    ) -> Result<(wl_surface::WlSurface, WlSurface)> {
        let comp: wl_compositor::WlCompositor = self.bind(5);
        let window = comp.create_surface(&self.queue.handle(), ());
        window.offset(1, 0);
        window.commit();
        self.sync(server)?;
        let surface = std::iter::from_fn(|| server.next_event())
            .find_map(|event| match event {
                WlEvent::SurfaceCommitted(c) => Some(c.surface),
                _ => None,
            })
            .expect("test surface was committed");
        Ok((window, surface))
    }

    fn receive(&mut self, server: &mut WaylandControl) -> Result<()> {
        server.flush()?;
        self.conn
            .prepare_read()
            .expect("no pending client events")
            .read()?;
        self.queue.dispatch_pending(&mut self.events)?;
        Ok(())
    }

    fn sync(&mut self, server: &mut WaylandControl) -> Result<()> {
        self.events.synced = false;
        self.conn.display().sync(&self.queue.handle(), 0);
        self.conn.flush()?;
        server.dispatch()?;
        self.receive(server)?;
        assert!(self.events.synced);
        Ok(())
    }

    fn expect_error(&self, server: &mut WaylandControl, object: u32, code: u32) -> Result<()> {
        assert_eq!(self.protocol_error(server)?, (object, code));
        Ok(())
    }

    fn protocol_error(&self, server: &mut WaylandControl) -> Result<(u32, u32)> {
        self.conn.flush()?;
        server.dispatch()?;
        server.flush()?;
        self.read_error()
    }

    fn read_error(&self) -> Result<(u32, u32)> {
        use wayland_client::protocol::wl_display::Error;
        let error = self
            .conn
            .prepare_read()
            .expect("no pending client events")
            .read()
            .expect_err("invalid request must fail");
        // libwayland translates these wl_display errors into errno. The
        // Rust client backend preserves the wire object and code.
        match error {
            WaylandError::Protocol(e) => Ok((e.object_id, e.code)),
            WaylandError::Io(e) if e.kind() == io::ErrorKind::InvalidInput => {
                Ok((1, Error::InvalidObject as u32))
            }
            WaylandError::Io(e) if e.kind() == io::ErrorKind::OutOfMemory => {
                Ok((1, Error::NoMemory as u32))
            }
            other => Err(other.into()),
        }
    }
}

use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as VirtualKeys,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
delegate_noop!(Client: ignore VirtualKeys);
delegate_noop!(Client: ignore ZwpVirtualKeyboardV1);

fn virtual_keyboard(
    server: &mut WaylandControl,
    index: usize,
) -> Result<(Connection, ZwpVirtualKeyboardV1)> {
    let peer = server.input_method_socket(index)?;
    let peer = Peer::from_socket(server, peer.into())?;
    let qh = peer.queue.handle();
    assert_eq!(peer.events.seats.len(), 1);
    let manager: VirtualKeys = peer.bind(1);
    let seat: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[0], 5, &qh, ());
    Ok((peer.conn, manager.create_virtual_keyboard(&seat, &qh, ())))
}

pub(super) fn physical_runtime() -> Result<Runtime<FixedLayout>> {
    let size = [MODE.width, MODE.height];
    Runtime::new(
        FixedLayout::default(),
        Renderer::new(size[0], size[1], None)?,
        axial_management::Rect::new([0; 2], size).expect("valid test viewport"),
        ViewportIcon::Physical,
        test_server("DP-5-Viewport")?,
        Input::new(600, 25),
        Clients::new("test".into(), SigSet::thread_get_mask()?, None),
    )
}

mod buffer_release;
mod connections;
mod drag;
mod foreign;
mod frames;
mod locking;
mod output_management;
mod readback;
mod seats;
mod shell_state;
mod shm_tree;
mod surfaces;
mod text_input;
mod workspace;
mod xdg_extras;
