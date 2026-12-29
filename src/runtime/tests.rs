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
struct FixedLayout {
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
mod buffer_release;
mod drag;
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

#[test]
fn buffer_preferences_are_sent_once_per_v6_surface_only() -> Result<()> {
    let mut server = test_server("test")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let v5: wl_compositor::WlCompositor = peer.bind(5);
    let v6: wl_compositor::WlCompositor = peer.bind(6);
    let old = v5.create_surface(&qh, ());
    let surface = v6.create_surface(&qh, ());
    let id = surface.id().protocol_id();
    peer.sync(&mut server)?;
    assert_eq!(peer.events.preferred_scales, [(id, 1)]);
    assert_eq!(
        peer.events.preferred_transforms,
        [(id, wl_output::Transform::Normal)]
    );

    old.commit();
    surface.set_buffer_scale(2);
    surface.set_buffer_transform(wl_output::Transform::_90);
    surface.commit();
    peer.sync(&mut server)?;
    assert_eq!(peer.events.preferred_scales.len(), 1);
    assert_eq!(peer.events.preferred_transforms.len(), 1);
    Ok(())
}

#[test]
fn global_removal_waits_for_each_notified_registry_and_only_times_out_legacy_peers() -> Result<()> {
    use wayland_client::protocol::wl_fixes::{self, WlFixes};
    let mut server = test_server("test")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let mut legacy = Peer::connect(&mut server, None)?;
    let fixes: WlFixes = peer.bind(2);
    let second = peer.conn.display().get_registry(&peer.queue.handle(), ());
    peer.sync(&mut server)?;
    server.publish_viewport(2, "temporary", [320, 200]);
    peer.sync(&mut server)?;
    let name = peer.events.globals["wl_output"];
    server.unpublish_viewport(2);
    let now = Instant::now();
    let grace = server.expire_outputs(now).expect("legacy client in flight");
    legacy.sync(&mut server)?;
    fixes.ack_global_remove(&peer.registry, name);
    peer.sync(&mut server)?;
    assert_eq!(server.expire_outputs(grace), None);
    // The second registry can still have a bind in flight after the legacy grace period.
    let _: wl_output::WlOutput = second.bind(name, 4, &peer.queue.handle(), ());
    fixes.destroy_registry(&second);
    peer.sync(&mut server)?;
    fixes.ack_global_remove(&peer.registry, name);
    peer.expect_error(
        &mut server,
        fixes.id().protocol_id(),
        wl_fixes::Error::InvalidAckRemove as u32,
    )
}

#[test]
fn global_removal_respects_private_outputs_and_v2_binding_lifetimes() -> Result<()> {
    use wayland_client::protocol::{wl_display, wl_fixes::WlFixes};
    let mut server = test_server("test")?;
    server.enable_screencopy(false, &[], None);
    let mut peer = Peer::connect(&mut server, None)?;
    let first: WlFixes = peer.bind(2);
    let second: WlFixes = peer.bind(2);
    server.publish_viewport(2, "private", [320, 200]);
    peer.sync(&mut server)?;
    let desktop = peer.events.globals["wl_output"];
    let (fd, _) = server.viewport_socket(CaptureSource::Virtual(2))?;
    let mut viewer = Peer::from_socket(&mut server, fd.into())?;
    let private = viewer.events.globals["wl_output"];
    assert_ne!(desktop, private);
    let fixes: WlFixes = viewer.bind(2);
    viewer.sync(&mut server)?;
    server.unpublish_viewport(2);
    assert_eq!(server.expire_outputs(Instant::now()), None);
    peer.sync(&mut server)?;
    viewer.sync(&mut server)?;
    assert_eq!(peer.events.removed_globals, [desktop]);
    assert_eq!(viewer.events.removed_globals, [private]);
    fixes.ack_global_remove(&viewer.registry, private);
    viewer.sync(&mut server)?;

    first.destroy();
    peer.sync(&mut server)?;
    assert_eq!(server.expire_outputs(Instant::now()), None);
    second.destroy();
    peer.sync(&mut server)?;
    let grace = server.expire_outputs(Instant::now()).expect("legacy grace");
    let rebound: WlFixes = peer.bind(2);
    peer.sync(&mut server)?;
    assert_eq!(server.expire_outputs(Instant::now()), None);
    assert_eq!(server.expire_outputs(grace), None);
    rebound.ack_global_remove(&peer.registry, desktop);
    peer.sync(&mut server)?;
    // A successful stale bind would show that the last ack leaked the global.
    let _: wl_output::WlOutput = peer.registry.bind(desktop, 4, &peer.queue.handle(), ());
    peer.expect_error(&mut server, 1, wl_display::Error::InvalidObject as u32)
}

#[test]
fn global_removal_limit_disconnects_without_further_client_input() -> Result<()> {
    use wayland_client::protocol::{wl_display, wl_fixes::WlFixes};
    let mut server = test_server("test")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let _: WlFixes = peer.bind(2);
    let (_window, surface) = peer.commit_surface(&mut server)?;
    for _ in 1..16 {
        peer.conn.display().get_registry(&peer.queue.handle(), ());
        peer.sync(&mut server)?;
    }
    // Sixteen live registries reach the 4096 pending-removal limit together.
    for _ in 0..256 {
        server.publish_viewport(2, "temporary", [320, 200]);
        server.unpublish_viewport(2);
        peer.sync(&mut server)?;
    }
    assert!(surface.is_alive());
    server.publish_viewport(2, "temporary", [320, 200]);
    server.unpublish_viewport(2);
    server.expire_outputs(Instant::now());
    assert!(!surface.is_alive());
    assert_eq!(peer.read_error()?, (1, wl_display::Error::NoMemory as u32));
    Ok(())
}

#[test]
fn destroying_a_registry_stops_only_its_global_announcements() -> Result<()> {
    use wayland_client::protocol::wl_fixes::WlFixes;
    let mut server = test_server("test")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let fixes: WlFixes = peer.bind(1);
    let second = peer.conn.display().get_registry(&peer.queue.handle(), ());
    peer.sync(&mut server)?;
    assert_eq!(peer.events.seats.len(), 2);
    fixes.destroy_registry(&second);
    fixes.destroy();
    peer.sync(&mut server)?;
    peer.events.seats.clear();
    server.add_seat("other", &Default::default())?;
    peer.sync(&mut server)?;
    assert_eq!(peer.events.seats.len(), 1);
    Ok(())
}

#[test]
fn alternating_senders_stay_responsive_among_idle_connections() -> Result<()> {
    let mut server = test_server("active")?;
    let mut a = Peer::connect(&mut server, None)?;
    let mut b = Peer::connect(&mut server, None)?;

    // More silent connections than the server can visit in one turn.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("wayland");
    let socket = ListeningSocket::bind_absolute(path.clone())?;
    let mut idle = Vec::new();
    for _ in 0..16 {
        idle.push(UnixStream::connect(&path)?);
        server.accept(&socket, |_| None)?;
    }
    a.sync(&mut server)?;
    b.sync(&mut server)?;
    a.sync(&mut server)?;

    // The first sender must not mask another connection that is already ready.
    for peer in [&mut a, &mut b] {
        peer.events.synced = false;
        peer.conn.display().sync(&peer.queue.handle(), 0);
        peer.conn.flush()?;
    }
    server.dispatch()?;
    for peer in [&mut a, &mut b] {
        peer.receive(&mut server)?;
        assert!(peer.events.synced);
    }
    Ok(())
}

#[test]
fn synchronized_descendants_are_latched_by_their_direct_parent() -> Result<()> {
    let mut server = test_server("nested")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let (leaf, surface) = peer.commit_surface(&mut server)?;
    let qh = peer.queue.handle();
    let comp: wl_compositor::WlCompositor = peer.bind(5);
    let subs: wl_subcompositor::WlSubcompositor = peer.bind(1);
    let root = comp.create_surface(&qh, ());
    let parent = comp.create_surface(&qh, ());
    let parent_role = subs.get_subsurface(&parent, &root, &qh, ());
    let leaf_role = subs.get_subsurface(&leaf, &parent, &qh, ());
    server.unchanged(&visible_surface(&surface));
    parent.commit();
    root.commit();
    peer.sync(&mut server)?;

    // A root commit cannot collect a new grandchild update on its own.
    leaf.frame(&qh, 1);
    leaf.commit();
    root.commit();
    peer.sync(&mut server)?;
    assert!(!server.callback_pending(&surface));

    // Only the first request was committed when the parent latched its child.
    parent.commit();
    leaf.frame(&qh, 2);
    leaf.commit();
    root.commit();
    peer.sync(&mut server)?;
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1]);

    parent.commit();
    root.commit();
    peer.sync(&mut server)?;
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1, 2]);
    // The leaf inherits synchronization until its parent also switches.
    // Release the cached commit only, leaving the fourth request pending.
    leaf_role.set_desync();
    leaf.frame(&qh, 3);
    leaf.commit();
    leaf.frame(&qh, 4);
    peer.sync(&mut server)?;
    assert!(!server.callback_pending(&surface));
    parent_role.set_desync();
    peer.sync(&mut server)?;
    assert!(server.callback_pending(&surface));
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1, 2, 3]);
    leaf.commit();
    peer.sync(&mut server)?;
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1, 2, 3, 4]);
    Ok(())
}

#[test]
fn frame_callbacks_do_not_consume_presentation_feedback() -> Result<()> {
    let mut server = WaylandControl::new(
        "presentation",
        OutputMode::new(96, 64, 165_000),
        &Default::default(),
        Default::default(),
        "seat0",
    )?;
    let mut peer = Peer::connect(&mut server, None)?;
    let (window, surface) = peer.commit_surface(&mut server)?;
    let clock: WpPresentation = peer.bind(2);
    let qh = peer.queue.handle();
    let visible = visible_surface(&surface);
    let begin = |server: &mut WaylandControl| {
        server.begin_frame(CaptureSource::Physical(0), visible.clone());
    };

    // A callback alone cannot tell the client when the frame was presented.
    server.unchanged(&visible);
    window.frame(&qh, 1);
    clock.feedback(&window, &qh, 1);
    window.commit();
    peer.sync(&mut server)?;
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1]);
    assert!(peer.events.feedback.is_empty());

    begin(&mut server);
    server.finish_frame(0, Some(Duration::from_nanos(6_060_606)));
    peer.sync(&mut server)?;
    assert!(matches!(
        peer.events.feedback.as_slice(),
        [(1, Some((6_060_606, _)))]
    ));
    assert_eq!(peer.events.last_refresh_ns, 6_060_606);

    window.frame(&qh, 2);
    clock.feedback(&window, &qh, 2);
    window.commit();
    peer.sync(&mut server)?;
    begin(&mut server);
    server.queue_flip(0);
    // A revoked flip must leave presentation feedback for the same image,
    // even if the output is restored with exactly the same mode.
    server.cancel_flip(0);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1]);
    assert_eq!(peer.events.feedback.len(), 1);
    begin(&mut server);
    server.queue_flip(0);
    server.finish_flip(0, Duration::from_nanos(12_121_212), 42);
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1, 2]);
    assert_eq!(peer.events.feedback[1..], [(2, Some((12_121_212, 42)))]);
    assert_eq!(peer.events.last_refresh_ns, 6_060_606);

    // v1 cannot encode a variable cadence. An on-demand viewport has
    // no clock even when it is published with a nominal output mode.
    let legacy: WpPresentation = peer.bind(1);
    legacy.feedback(&window, &qh, 3);
    window.commit();
    peer.sync(&mut server)?;
    begin(&mut server);
    server.finish_frame(0, Some(Duration::from_millis(30)));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.feedback[2], (3, Some((30_000_000, 0))));
    assert_eq!(peer.events.last_refresh_ns, 0);

    server.publish_viewport(1, "shared", [96, 64]);
    clock.feedback(&window, &qh, 4);
    window.commit();
    peer.sync(&mut server)?;
    // A copy cannot claim feedback until the surface leaves the display.
    server.begin_frame(CaptureSource::Virtual(1), visible.clone());
    server.finish_frame(0, Some(Duration::from_millis(40)));
    assert!(visible.presentation_requested());
    server.begin_frame(CaptureSource::Physical(0), Default::default());
    server.finish_frame(0, Some(Duration::from_millis(45)));
    server.begin_frame(CaptureSource::Virtual(1), visible);
    server.finish_frame(0, Some(Duration::from_millis(50)));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.feedback[3], (4, Some((50_000_000, 0))));
    assert_eq!(peer.events.last_refresh_ns, 0);
    Ok(())
}

#[test]
fn reverse_flips_cannot_consume_callbacks_for_a_newer_image() -> Result<()> {
    let mut server = test_server("slow")?;
    server.add_output("fast", OutputMode::new(96, 64, 165_000))?;
    let mut peer = Peer::connect(&mut server, None)?;
    let (window, surface) = peer.commit_surface(&mut server)?;
    let visible = visible_surface(&surface);
    let clock: WpPresentation = peer.bind(2);
    let qh = peer.queue.handle();
    let mut commit = |server: &mut WaylandControl, id| {
        window.offset(1, 0);
        window.frame(&qh, id);
        window.commit();
        peer.sync(server)
    };
    for output in [0, 1] {
        let id = output as u32 + 1;
        clock.feedback(&window, &qh, id);
        commit(&mut server, id)?;
        server.begin_frame(CaptureSource::Physical(output), visible.clone());
        server.queue_flip(output);
    }
    commit(&mut server, 3)?;
    for output in [1, 0] {
        server.finish_flip(output, Duration::from_millis(20), 1);
        server.finish_idle_callbacks(&surface);
    }
    peer.sync(&mut server)?;
    assert!(matches!(
        peer.events.feedback.as_slice(),
        [(2, Some(_)), (1, Some(_))]
    ));
    assert_eq!(peer.events.frames, [1, 2]);
    assert!(server.callback_pending(&surface));
    server.unchanged(&visible);
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1, 2, 3]);
    Ok(())
}

#[test]
fn only_the_private_ime_connection_can_grab_input_and_inject_keys() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    server.add_seat("other", &Default::default())?;
    let panel = server.layer_socket(0, Some(0))?;
    let panel = Peer::from_socket(&mut server, panel.into())?;
    let peer = server.input_method_socket(0)?;
    let ime = Peer::from_socket(&mut server, peer.into())?;
    let app = Peer::connect(&mut server, None)?;
    assert_eq!(app.events.seats.len(), 2);
    assert_eq!(ime.events.seats.len(), 1);
    assert!(
        !ime.events
            .globals
            .contains_key("ext_session_lock_manager_v1")
    );
    assert!(app.events.globals.contains_key("zwp_text_input_manager_v3"));
    for name in [
        "zwp_input_method_manager_v2",
        "zwp_virtual_keyboard_manager_v1",
    ] {
        assert!(ime.events.globals.contains_key(name));
        assert!(!panel.events.globals.contains_key(name));
        assert!(!app.events.globals.contains_key(name));
    }
    Ok(())
}

#[test]
fn handoff_projects_only_single_seat_devices() -> Result<()> {
    use smithay::backend::input::{Axis, KeyState};
    use smithay::input::pointer::AxisFrame;

    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    // Bind both globals, but initially get devices only on the second.
    let first: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[0], 5, &qh, ());
    let second: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[1], 5, &qh, ());
    let second_keyboard = second.get_keyboard(&qh, ());
    let pointer = second.get_pointer(&qh, ());
    let manager: ZwpRelativePointerManagerV1 = peer.bind(1);
    let _relative = manager.get_relative_pointer(&pointer, &qh, ());
    let gestures: ZwpPointerGesturesV1 = peer.bind(3);
    let _hold = gestures.get_hold_gesture(&pointer, &qh, ());
    let warp: WpPointerWarpV1 = peer.bind(1);
    let (window, surface) = peer.commit_surface(&mut server)?;
    let point = |server: &mut WaylandControl| {
        server.pointer_motion([5.; 2], Some((surface.clone(), [3.; 2])), 1, None);
    };
    let key = |server: &mut WaylandControl, code: u32| {
        for state in [KeyState::Pressed, KeyState::Released] {
            server.keyboard_input((code + 8).into(), state, 2);
        }
    };
    server.select_seat(1);
    server.focus(Some(surface.clone()));
    // Enter establishes the local position. Xwayland would add the incoming
    // delta again on the first click if there is no intervening motion.
    let motion = smithay::input::pointer::RelativeMotionEvent {
        delta: (1., 2.).into(),
        delta_unaccel: (3., 4.).into(),
        utime: 1000,
    };
    server.pointer_motion(
        [4., 3.],
        Some((surface.clone(), [2., 1.])),
        1,
        Some(&motion),
    );
    peer.sync(&mut server)?;
    assert!(peer.events.pointer_enter.is_some());
    assert!(peer.events.relative.is_empty());
    server.pointer_motion([5.; 2], Some((surface.clone(), [3.; 2])), 2, Some(&motion));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.relative, [[1., 2., 3., 4.]]);
    peer.events.relative.clear();

    // Handing off an inactive one-shot lock must not consume it.
    let constraints: ZwpPointerConstraintsV1 = peer.bind(1);
    let locked = constraints.lock_pointer(&window, &pointer, None, Lifetime::Oneshot, &qh, ());
    peer.sync(&mut server)?;
    server.pointer_button(272, true, 1);
    server.select_seat(0);
    server.focus(Some(surface.clone()));
    point(&mut server);
    use axial_wl::SharedDevices::{Both, Keyboard, Pointer};
    let owner = |server: &WaylandControl| {
        server
            .client_info(&surface)
            .expect("live client")
            .input_owner
    };
    assert_eq!(server.toplevel_seat(&surface), Some("other"));
    assert_eq!(owner(&server), Some((1, Both)));
    assert!(server.claim_input(&surface, 2).is_err());
    server.select_seat(1);
    server.pointer_button(272, false, 2);
    server.keyboard_input(38u32.into(), KeyState::Pressed, 2);
    server.select_seat(0);
    assert!(server.claim_input(&surface, 3).is_err());
    server.select_seat(1);
    server.keyboard_input(38u32.into(), KeyState::Released, 3);
    peer.sync(&mut server)?;
    peer.events.key_devices.clear();
    peer.events.keys.clear();
    server.select_seat(0);
    // Ctrl on the incoming Seat may be part of the directional focus shortcut.
    server.keyboard_input(37u32.into(), KeyState::Pressed, 4);
    assert_eq!(server.claim_input(&surface, 4), Ok(Some(1)));
    server.keyboard_input(37u32.into(), KeyState::Released, 4);
    peer.sync(&mut server)?;
    peer.events.key_devices.clear();
    peer.events.keys.clear();
    point(&mut server);
    server.pointer_button(272, true, 4);
    server.pointer_button(272, false, 5);
    assert_eq!(server.toplevel_seat(&surface), Some("seat0"));
    assert_eq!(owner(&server), Some((0, Both)));
    server.pointer_axis(AxisFrame::new(6).value(Axis::Vertical, 15.));
    server.select_seat(1);
    point(&mut server);
    assert!(server.pointer_focus().is_none());
    server.pointer_axis(AxisFrame::new(7).value(Axis::Vertical, 15.));
    key(&mut server, 31);
    server.select_seat(0);
    key(&mut server, 30);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.button_states, [true, false, true, false]);
    assert_eq!(peer.events.axis_times, [6]);
    assert_eq!(
        peer.events.key_devices,
        [second_keyboard.id().protocol_id(); 2]
    );
    assert_eq!(peer.events.keys[0].0, 30);

    // An IME returns unconsumed keys via the source virtual keyboard. The
    // app only has a keyboard on the wire seat. The other source is inactive.
    let (fd, size) = peer.events.keymap.as_ref().expect("wire keymap");
    for i in 0..2 {
        let (ime, vk) = virtual_keyboard(&mut server, i)?;
        vk.keymap(1, fd.as_fd(), *size);
        vk.key(8, 40 + i as u32, 1);
        vk.key(9, 40 + i as u32, 0);
        ime.flush()?;
        server.dispatch()?;
    }
    peer.sync(&mut server)?;
    assert_eq!(
        peer.events.key_devices,
        [second_keyboard.id().protocol_id(); 4]
    );
    assert_eq!([peer.events.keys[2].0, peer.events.keys[3].0], [40; 2]);

    let serial = peer
        .events
        .pointer_enter
        .expect("test client must have entered the pointer surface");
    // Both cursor protocols reply on the bound pointer but update only the
    // source Seat. A stale serial must not hide its cursor.
    while server.next_event().is_some() {}
    let shapes: WpCursorShapeManagerV1 = peer.bind(1);
    let device = shapes.get_pointer(&pointer, &qh, ());
    let comp: wl_compositor::WlCompositor = peer.bind(5);
    let cursor = comp.create_surface(&qh, ());
    device.set_shape(serial, Shape::Text);
    pointer.set_cursor(serial, Some(&cursor), 1, 0);
    pointer.set_cursor(serial.wrapping_sub(1), None, 0, 0);
    warp.warp_pointer(&window, &pointer, 1., 1., serial);
    peer.sync(&mut server)?;
    {
        use smithay::input::pointer::{CursorIcon, CursorImageStatus};
        let mut images =
            std::iter::from_fn(|| server.next_event()).filter_map(|event| match event {
                WlEvent::CursorImageChanged(seat, image) => Some((seat, image)),
                _ => None,
            });
        assert!(
            matches!(images.next(), Some((seat, CursorImageStatus::Named(CursorIcon::Text))) if seat == "seat0")
        );
        assert!(
            matches!(images.next(), Some((seat, CursorImageStatus::Surface(s))) if seat == "seat0" && s.id().protocol_id() == cursor.id().protocol_id())
        );
        assert!(images.next().is_none());
    }
    assert!(server.take_pointer_warp().is_none());
    assert_eq!(
        server.constrain_pointer(&surface, [2., 2., 20., 20.], [1.; 2], [5.; 2], [6., 7.]),
        Some([5.; 2])
    );
    assert!(server.pointer_locked_on(&surface));
    let frames = peer.events.pointer_frames;
    server.pointer_relative_motion(&motion);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.relative, [[1., 2., 3., 4.]]);
    assert_eq!(peer.events.pointer_frames, frames + 1);
    server.focus(None);
    assert!(!server.pointer_locked_on(&surface));
    server.focus(Some(surface.clone()));
    locked.destroy();
    warp.warp_pointer(&window, &pointer, 1.5, 2., serial);
    peer.sync(&mut server)?;
    assert_eq!(
        server.take_pointer_warp(),
        Some(("seat0".into(), surface.clone(), [1.5, 2.]))
    );
    server.gesture_hold_begin(8, 2);

    // A late second binding must immediately regain independent input.
    warp.warp_pointer(&window, &pointer, 2., 2., serial);
    let first_keyboard = first.get_keyboard(&qh, ());
    peer.sync(&mut server)?;
    assert!(peer.events.pointer_enter.is_none());
    assert!(server.take_pointer_warp().is_none());
    assert!(matches!(
        peer.events.holds.as_slice(),
        [
            hold::Event::Begin { fingers: 2, .. },
            hold::Event::End { cancelled: 1, .. }
        ]
    ));
    key(&mut server, 32);
    server.select_seat(1);
    server.focus(Some(surface.clone()));
    key(&mut server, 33);
    peer.sync(&mut server)?;
    let a = first_keyboard.id().protocol_id();
    let b = second_keyboard.id().protocol_id();
    assert_eq!(&peer.events.key_devices[4..], &[a, a, b, b]);
    assert_eq!(owner(&server), Some((1, Pointer)));
    // Losing focus invalidates the input serial, not the launcher identity.
    server.focus(None);
    assert_eq!(server.recent_input_seat(std::process::id()), Some(1));
    server.reset_activation();
    assert_ne!(server.recent_input_seat(std::process::id()), Some(1));

    // Only the singleton device is projected. Swap the capabilities on the
    // same connection to exercise retirement of the previous projection too.
    server.select_seat(0);
    for expected in [a, b] {
        assert_eq!(server.claim_input(&surface, 9), Ok(Some(1)));
        server.focus(Some(surface.clone()));
        point(&mut server);
        peer.events.key_devices.clear();
        peer.events.button_states.clear();
        key(&mut server, 34);
        server.pointer_button(272, true, 10);
        server.pointer_button(272, false, 11);
        peer.sync(&mut server)?;
        assert_eq!(peer.events.key_devices, [expected; 2]);
        assert_eq!(peer.events.button_states, [true, false]);
        if expected == a {
            first_keyboard.release();
            first.get_pointer(&qh, ());
            peer.sync(&mut server)?;
            assert_eq!(owner(&server), Some((1, Keyboard)));
        }
    }
    Ok(())
}

#[test]
fn owned_layer_follows_its_source_across_device_changes() -> Result<()> {
    use smithay::backend::input::KeyState;
    use wayland_protocols_wlr::layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
        zwlr_layer_surface_v1::{KeyboardInteractivity, ZwlrLayerSurfaceV1},
    };
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    for devices_first in [true, false] {
        server.select_seat(1);
        let fd = server.layer_socket(0, Some(0))?;
        let mut peer = Peer::from_socket(&mut server, fd.into())?;
        let qh = peer.queue.handle();
        assert_eq!(
            peer.events.seats.len(),
            1,
            "a private panel sees only its owner"
        );
        let owner: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[0], 5, &qh, ());
        let mut keyboard = devices_first.then(|| owner.get_keyboard(&qh, ()));
        let comp: wl_compositor::WlCompositor = peer.bind(5);
        let shell: ZwlrLayerShellV1 = peer.bind(1);
        let window = comp.create_surface(&qh, ());
        let layer: ZwlrLayerSurfaceV1 =
            shell.get_layer_surface(&window, None, Layer::Overlay, "test".into(), &qh, ());
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.set_size(1, 1);
        window.commit();
        peer.sync(&mut server)?;
        let single: WpSinglePixelBufferManagerV1 = peer.bind(1);
        let buffer = single.create_u32_rgba_buffer(0, 0, 0, u32::MAX, &qh, ());
        window.attach(Some(&buffer), 0, 0);
        window.commit();
        peer.sync(&mut server)?;
        let root = server.mapped_layers(0, Some(0))[0].0.wl_surface().clone();
        assert!(axial_wl::accepts_layer_input(&root, 1));
        assert!(!axial_wl::accepts_layer_input(&root, 0));
        let key = |server: &mut WaylandControl| {
            for state in [KeyState::Pressed, KeyState::Released] {
                server.keyboard_input((30 + 8u32).into(), state, 2);
            }
        };
        server.focus(Some(root.clone()));
        let point = |server: &mut WaylandControl| {
            server.pointer_motion([5.; 2], Some((root.clone(), [0.5; 2])), 1, None);
        };
        point(&mut server);
        if !devices_first {
            key(&mut server);
            keyboard = Some(owner.get_keyboard(&qh, ()));
        }
        let keyboard = keyboard.expect("one keyboard");
        let first = keyboard.id().protocol_id();
        let _pointer = owner.get_pointer(&qh, ());
        peer.sync(&mut server)?;
        assert!(peer.events.pointer_enter.is_some());
        server.pointer_button(272, true, 1);
        server.pointer_button(272, false, 2);
        key(&mut server);
        server.select_seat(0);
        assert!(server.claim_input(&root, 1).is_err());
        point(&mut server);
        assert!(server.pointer_focus().is_none());
        server.focus(Some(root.clone()));
        assert!(server.keyboard_focus().is_none());
        key(&mut server);
        peer.sync(&mut server)?;
        assert!(peer.events.pointer_enter.is_some());
        assert_eq!(peer.events.button_states, [true, false]);
        assert_eq!(
            peer.events.key_events,
            [
                (first, "enter"),
                (first, "modifiers"),
                (first, "key"),
                (first, "key")
            ]
        );
        server.select_seat(1);
        peer.events.key_events.clear();
        keyboard.release();
        let next = owner.get_keyboard(&qh, ()).id().protocol_id();
        peer.sync(&mut server)?;
        key(&mut server);
        peer.sync(&mut server)?;
        assert!(peer.events.pointer_enter.is_some());
        assert_eq!(peer.events.button_states, [true, false]);
        assert_eq!(
            peer.events.key_events,
            [
                (next, "enter"),
                (next, "modifiers"),
                (next, "key"),
                (next, "key")
            ]
        );
        server.release_routes(axial_wl::RouteChange::Viewport);
        assert!(server.mapped_layers(0, Some(0)).is_empty());
    }
    Ok(())
}

#[test]
fn detached_launch_requires_a_single_unused_seat_hint() -> Result<()> {
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    server.select_seat(1);
    server.note_launch();
    server.select_seat(0);
    assert_eq!(server.launch_seat(None), Some(1));
    assert_eq!(server.launch_seat(None), None);
    server.note_launch();
    server.select_seat(1);
    server.note_launch();
    assert_eq!(server.launch_seat(None), None);
    server.note_launch();
    assert_eq!(server.launch_seat(Some(1)), Some(1));
    assert_eq!(server.launch_seat(None), None);
    Ok(())
}

#[test]
fn keyboard_advertises_repeat_rate_and_delay_in_wire_order() -> Result<()> {
    // Smithay accepts delay first. Swapping these starts repeating an
    // ordinary tap after 25 ms at 600 keys per second.
    for keyboard in [
        KeyboardConfig::default(),
        KeyboardConfig {
            repeat_rate: 0,
            repeat_delay_ms: 400,
            ..Default::default()
        },
    ] {
        let mut server = WaylandControl::new(
            "DP-5-Viewport",
            MODE,
            &keyboard,
            Default::default(),
            "seat0",
        )?;
        let mut peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let seat: wl_seat::WlSeat = peer.bind(5);
        let _kbd = seat.get_keyboard(&qh, ());
        peer.sync(&mut server)?;
        assert_eq!(
            peer.events.repeat,
            Some((keyboard.repeat_rate, keyboard.repeat_delay_ms))
        );
    }
    Ok(())
}

#[test]
fn layer_size_validation_ends_at_role_destruction_and_resumes_on_reuse() -> Result<()> {
    use wayland_protocols_wlr::layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
        zwlr_layer_surface_v1::{Anchor, Error, ZwlrLayerSurfaceV1},
    };

    let mut server = test_server("DP-5-Viewport")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let comp: wl_compositor::WlCompositor = peer.bind(5);
    let shell: ZwlrLayerShellV1 = peer.bind(1);
    let surface = comp.create_surface(&qh, ());
    let create =
        || shell.get_layer_surface(&surface, None, Layer::Background, "test".into(), &qh, ());
    let layer = create();
    layer.set_anchor(Anchor::all());
    surface.commit();
    // Qt detaches the buffer after destroying the layer object.
    layer.destroy();
    surface.attach(None, 0, 0);
    surface.commit();
    peer.sync(&mut server)?;

    let fresh: ZwlrLayerSurfaceV1 = create();
    surface.commit();
    peer.expect_error(
        &mut server,
        fresh.id().protocol_id(),
        Error::InvalidSize as u32,
    )?;
    Ok(())
}

#[test]
fn invalid_geometry_and_size_hints_only_disconnect_the_offending_client() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    for case in 0..4 {
        let peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let comp: wl_compositor::WlCompositor = peer.bind(5);
        let xdg: xdg_wm_base::XdgWmBase = peer.bind(3);
        let root = comp.create_surface(&qh, ());
        let shell = xdg.get_xdg_surface(&root, &qh, ());
        let top = shell.get_toplevel(&qh, ());
        let (id, code) = match case {
            0 => {
                top.set_min_size(-1, 0);
                (top.id(), xdg_toplevel::Error::InvalidSize as u32)
            }
            1 => {
                top.set_min_size(100, 50);
                top.set_max_size(0, 40);
                root.commit();
                (top.id(), xdg_toplevel::Error::InvalidSize as u32)
            }
            2 => {
                shell.set_window_geometry(0, 0, 0, 2);
                (shell.id(), xdg_surface::Error::InvalidSize as u32)
            }
            _ => {
                let pos = xdg.create_positioner(&qh, ());
                pos.set_parent_size(1, -1);
                (pos.id(), xdg_positioner::Error::InvalidInput as u32)
            }
        };
        peer.expect_error(&mut server, id.protocol_id(), code)?;
    }
    Ok(())
}

#[test]
fn over_quota_client_is_destroyed_without_waiting_for_more_input() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    let surfaces = |server: &mut WaylandControl| -> Result<_> {
        let peer = Peer::connect(server, None)?;
        let qh = peer.queue.handle();
        let comp: wl_compositor::WlCompositor = peer.bind(5);
        let subs: wl_subcompositor::WlSubcompositor = peer.bind(1);
        let surface = comp.create_surface(&qh, ());
        Ok((peer.conn, qh, surface, comp, subs))
    };
    let (good, qh, live, comp, _) = surfaces(&mut server)?;
    let check = |server: &mut WaylandControl, conn: &Connection, destroyed| -> Result<()> {
        conn.flush()?;
        server.dispatch()?;
        // Keep the peer open. Marking it dead without running the destructors
        // used to retain its objects until an unrelated request.
        let count = std::iter::from_fn(|| server.next_event())
            .filter(|e| matches!(e, WlEvent::SurfaceDestroyed(surface) if !surface.is_alive()))
            .count();
        assert_eq!(count, destroyed);
        Ok(())
    };

    let (bad, handle, waiting, _, _) = surfaces(&mut server)?;
    for _ in 0..65 {
        waiting.frame(&handle, 1);
    }
    check(&mut server, &bad, 1)?;

    let (bad, handle, parent, compositor, subs) = surfaces(&mut server)?;
    let child = compositor.create_surface(&handle, ());
    let _role = subs.get_subsurface(&child, &parent, &handle, ());
    for _ in 0..1025 {
        child.commit();
    }
    check(&mut server, &bad, 2)?;

    let (bad, handle, _, compositor, _) = surfaces(&mut server)?;
    let region = compositor.create_region(&handle, ());
    for i in 0..1025 {
        region.add(i, 0, 1, 1);
    }
    check(&mut server, &bad, 1)?;

    // Finished transactions and destroyed surfaces must return their quota.
    for _ in 0..65 {
        let temporary = comp.create_surface(&qh, ());
        temporary.frame(&qh, 1);
        temporary.commit();
        temporary.destroy();
    }
    for _ in 0..1025 {
        live.commit();
    }
    live.offset(1, 0);
    live.commit();
    good.flush()?;
    server.dispatch()?;
    assert!(std::iter::from_fn(|| server.next_event()).any(|event| {
        matches!(event, WlEvent::SurfaceCommitted(commit) if commit.surface.is_alive())
    }));
    Ok(())
}

fn physical_runtime() -> Result<Runtime<FixedLayout>> {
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

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn completion_before_the_ping_wins_over_the_watchdog() -> Result<()> {
    let mut rt = physical_runtime()?;
    let (ping, received) = std::sync::mpsc::channel();
    rt.renderer
        .notify_completion(move || ping.send(()).expect("watchdog receiver"))?;
    let mut scene = Composition::default();
    let frame = rt.renderer.prepare(&mut scene, TARGETS[0], &[], None);
    rt.renderer.render(frame, 0.)?;
    let started = Instant::now();
    let deadline = started + FRAME_TIMEOUT;
    let mut gpu = Some(Submission {
        started,
        deadline,
        copy: rt
            .control
            .begin_copy(CaptureSource::Physical(0), CapturePass::Display),
        lock: None,
        revoked: false,
        measure: None,
    });
    // The waiter has sent the result, but calloop has not dispatched the ping.
    received.recv_timeout(FRAME_TIMEOUT)?;
    let mut screens = [Screen::new(MODE, TARGETS)];
    // A pause and resume after submission cannot make this image publishable again.
    rt.revalidate_frames(&mut gpu, &mut screens, None, false);
    rt.revalidate_frames(&mut gpu, &mut screens, None, true);
    let (job, done) = rt
        .poll_submission(&mut gpu, deadline, false)?
        .expect("retire on deadline");
    assert!(job.revoked);
    assert_eq!(done.target, TARGETS[0]);
    assert!(rt.poll_submission(&mut gpu, deadline, true)?.is_none());
    assert!(rt.renderer.in_flight().is_none());
    Ok(())
}

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn same_size_viewports_keep_independent_pixels_and_damage() -> Result<()> {
    let mut other_state = Composition::default();
    let mut source_state = Composition::default();
    let size = [MODE.width, MODE.height];
    let mut server = physical_runtime()?;
    server.renderer.enable_timing()?;
    let red = [DrawItem::new(
        [0., 0., 2., 2.],
        Content::Solid([1., 0., 0., 1.]),
    )];
    let a = CaptureSource::Virtual(1);
    let b = CaptureSource::Virtual(2);
    let first = server.offscreen_target(a, size)?;
    let original = server
        .renderer
        .render_offscreen(&mut source_state, first, &red, 0.)?;
    let other = server.offscreen_target(b, size)?;
    assert_ne!(first, other);
    let blank = server
        .renderer
        .render_offscreen(&mut other_state, other, &[], 0.)?;
    assert!(original != blank);

    let mut resume = |server: &mut Runtime<FixedLayout>, expected_pixels| -> Result<()> {
        let target = server.offscreen_target(a, size)?;
        let pixels = server
            .renderer
            .render_offscreen(&mut source_state, target, &red, 0.)?;
        assert!(pixels == original);
        let timing = server.renderer.timing().expect("timing enabled");
        assert_eq!(timing.redraw_pixels, expected_pixels);
        Ok(())
    };
    resume(&mut server, 0)?;
    // Returning to a previous size must start from an invalidated image.
    server.offscreen_target(a, [8, 8])?;
    resume(&mut server, u64::from(size[0]) * u64::from(size[1]))?;
    Ok(())
}

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn shm_tree_pixels_hit_testing_and_presentation() -> Result<()> {
    const FIRST: RenderTargetId = RenderTargetId::FIRST;
    const SECOND: RenderTargetId = RenderTargetId::SECOND;
    fn placement(items: &mut [LayoutItem]) -> &mut WindowPlacement {
        let LayoutItem::Window(window) = &mut items[0] else {
            panic!("expected a mapped window")
        };
        window
    }
    fn at(frame: &[u8], x: usize, y: usize) -> [u8; 4] {
        frame.as_chunks::<4>().0[y * MODE.width as usize + x]
    }
    let mut scene = Composition::default();
    let mut render = |gpu: &mut Renderer, target, items: &[DrawItem]| {
        gpu.render_offscreen(&mut scene, target, items, 0.)
    };
    let size = [MODE.width, MODE.height];
    let mut control = test_server("DP-5-Viewport")?;
    control.enable_background_effect();
    let dir = tempfile::tempdir()?;
    let socket = dir.path().join("wayland");
    let clients = ListeningSocket::bind_absolute(socket.clone())?;
    let mut server = Runtime::new(
        FixedLayout::default(),
        Renderer::new(size[0], size[1], None)?,
        axial_management::Rect::new([0; 2], size).expect("valid test viewport"),
        ViewportIcon::Virtual,
        control,
        Input::new(600, 25),
        Clients::new(
            socket.clone().into_os_string(),
            SigSet::thread_get_mask()?,
            None,
        ),
    )?;
    let mut event_loop = EventLoop::<Runtime<FixedLayout>>::try_new()?;
    server.register_wayland(&event_loop, clients)?;
    let conn = Connection::from_socket(UnixStream::connect(socket)?)?;
    let mut queue = conn.new_event_queue::<Client>();
    let qh = queue.handle();
    let mut client = Client::default();
    let mut sync = |client: &mut Client, rt: &mut Runtime<FixedLayout>| -> Result<()> {
        client.synced = false;
        conn.display().sync(&qh, 0);
        conn.flush()?;
        let until = Instant::now() + Duration::from_secs(3);
        while !client.synced {
            if Instant::now() > until {
                return Err("private Wayland roundtrip timed out".into());
            }
            event_loop.dispatch(Some(Duration::from_millis(2)), rt)?;
            if let Some(error) = rt.error.take() {
                return Err(error);
            }
            rt.control.flush()?;
            if let Some(reader) = conn.prepare_read() {
                match reader.read() {
                    Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                    result => {
                        result?;
                    }
                }
            }
            queue.dispatch_pending(client)?;
        }
        Ok(())
    };
    let registry = conn.display().get_registry(&qh, ());
    sync(&mut client, &mut server)?;
    let comp: wl_compositor::WlCompositor =
        registry.bind(client.globals["wl_compositor"], 5, &qh, ());
    let subs: wl_subcompositor::WlSubcompositor =
        registry.bind(client.globals["wl_subcompositor"], 1, &qh, ());
    let shm: wl_shm::WlShm = registry.bind(client.globals["wl_shm"], 1, &qh, ());
    let seat: wl_seat::WlSeat = registry.bind(client.globals["wl_seat"], 5, &qh, ());
    let _keyboard = seat.get_keyboard(&qh, ());
    let pointer = seat.get_pointer(&qh, ());
    let manager: ZwpRelativePointerManagerV1 = registry.bind(
        client.globals["zwp_relative_pointer_manager_v1"],
        1,
        &qh,
        (),
    );
    let _relative = manager.get_relative_pointer(&pointer, &qh, ());
    let xdg: xdg_wm_base::XdgWmBase = registry.bind(client.globals["xdg_wm_base"], 1, &qh, ());
    let root = comp.create_surface(&qh, ());
    let shell = xdg.get_xdg_surface(&root, &qh, ());
    let top = shell.get_toplevel(&qh, ());
    top.set_max_size(1, 1);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(client.configured);

    // The size limit applies per image, including the last image in a grown pool.
    const IMAGE: i32 = 3840 * 2160 * 4;
    for initial in [IMAGE, 3 * IMAGE] {
        let file = tempfile::tempfile()?;
        file.set_len(initial as u64)?;
        let pool = shm.create_pool(file.as_fd(), initial, &qh, ());
        for offset in [0, IMAGE, 2 * IMAGE] {
            if offset == IMAGE && initial == IMAGE {
                sync(&mut client, &mut server)?;
                file.set_len((3 * IMAGE) as u64)?;
                pool.resize(3 * IMAGE);
            }
            let buffer = pool.create_buffer(
                offset,
                3840,
                2160,
                3840 * 4,
                wl_shm::Format::Xrgb8888,
                &qh,
                (),
            );
            buffer.destroy();
        }
        pool.destroy();
        sync(&mut client, &mut server)?;
    }

    let child = comp.create_surface(&qh, ());
    let role = subs.get_subsurface(&child, &root, &qh, ());
    role.set_position(2, 1);
    let mut file = tempfile::tempfile()?;
    // Deliberately pad each row and put both buffers at nonzero offsets.
    let mut data = vec![0x71; 240];
    for row in 0..6 {
        let p = row * 36 + 4;
        data[p..p + 32].copy_from_slice(&[0, 0, 255, 0].repeat(8));
    }
    data[220..228].copy_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
    file.write_all(&data)?;
    let pool = shm.create_pool(file.as_fd(), 240, &qh, ());
    let red = pool.create_buffer(4, 8, 6, 36, wl_shm::Format::Xrgb8888, &qh, ());
    let pair = pool.create_buffer(220, 2, 1, 8, wl_shm::Format::Argb8888, &qh, ());
    child.set_buffer_transform(wayland_client::protocol::wl_output::Transform::_90);
    child.attach(Some(&pair), 0, 0);
    child.frame(&qh, 1);
    child.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.surfaces.is_empty());
    assert_eq!(client.releases, 0);

    // The new minimum temporarily exceeds the old maximum, but this commit
    // resets the width limit and sets a valid height limit.
    top.set_min_size(2, 0);
    top.set_max_size(0, 3);
    shell.set_window_geometry(1, 0, 3, 3);
    root.set_buffer_scale(2);
    root.attach(Some(&red), 0, 0);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.releases, 2);
    let mut layout = server
        .wm
        .layout(&server.desktop.view(&server.control), Instant::now());
    let list = server.desktop.draw(&layout)?;
    assert_eq!(list.surfaces.normal.len(), 2);
    file.write_all_at(&[0; 240], 0)?;
    let pixels = render(&mut server.renderer, FIRST, &list.items)?;
    assert_eq!(at(&pixels, 3, 6), [0, 0, 255, 255]);
    assert_eq!(at(&pixels, 12, 11), [0, 255, 0, 255]);
    assert_eq!(at(&pixels, 12, 15), [255, 0, 0, 255]);
    // Shrink the frame horizontally and grow it vertically before a commit.
    // At 2x camera zoom the rotated child's first row stays two pixels high.
    // Only the last row extends, and the extension is not an input surface.
    let w = placement(&mut layout.items);
    w.scale_to_fit = false;
    let previous = std::mem::replace(&mut w.size, [1., 7.]);
    // Halfway from 6x6 to 2x14, the visible frame is 4x10.
    w.transition = Some(WindowTransition {
        from: [7., 6., 6., 6.],
        easing: BezierSample {
            t: 0.5,
            y: [0., 1.],
        },
    });
    let resized = render(
        &mut server.renderer,
        FIRST,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&resized, 9, 9), [0, 255, 0, 255]);
    assert_eq!(at(&resized, 9, 10), [255, 0, 0, 255]);
    assert_eq!(at(&resized, 9, 15), [255, 0, 0, 255]);
    assert_eq!(at(&resized, 11, 9), [0, 0, 0, 255]);
    assert!(server.desktop.hit_at(&layout, None, [8., 15.])?.is_none());
    let w = placement(&mut layout.items);
    w.scale_to_fit = true;
    w.size = previous;
    w.transition = None;
    // The focus ring follows XDG geometry, including its offset from the
    // buffer. The covered edge still belongs to the same input surface.
    let edge = [8., 7.];
    let hit = server
        .desktop
        .hit_on(&layout, None, None, edge, 0, 0)?
        .expect("test pointer position intersects a window");
    let w = placement(&mut layout.items);
    w.outline = Some(Outline {
        decoration: Decoration::solid([1.; 4]),
        shader: ShaderId::DEFAULT,
    });
    let framed = server.desktop.draw(&layout)?;
    let frame = render(&mut server.renderer, FIRST, &framed.items)?;
    assert_eq!(at(&frame, 8, 7), [255; 4]);
    assert_eq!(at(&frame, 6, 7), at(&pixels, 6, 7));
    assert!(server.desktop.hit_on(&layout, None, None, edge, 0, 0)? == Some(hit.clone()));
    let w = placement(&mut layout.items);
    // The child and root share one frame. Only the top left is rounded.
    w.size = [12., 12.];
    w.corners = Corners {
        target: [10, 0, 0, 0],
        animated: None,
    };
    let corner = [7.5, 6.5];
    assert!(server.desktop.hit_at(&layout, None, corner)?.is_none());
    assert!(
        server
            .desktop
            .hit_at(&layout, Some(&hit.surface), corner)?
            .is_some()
    );
    assert!(server.desktop.hit_at(&layout, None, [30.5, 6.5])?.is_some());
    let rounded = render(
        &mut server.renderer,
        FIRST,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&rounded, 7, 6), [0, 0, 0, 255]);
    assert_eq!(at(&rounded, 10, 9), [255; 4]); // On the arc, outside the old 2 px strips.
    assert_eq!(at(&rounded, 30, 6), [255; 4]);

    // A radius-only update changes the rendered corners, not the input outline.
    let w = placement(&mut layout.items);
    w.corners.animated = Some([1.75, 10., 10., 0.]);
    assert!(server.desktop.hit_at(&layout, None, corner)?.is_none());
    assert!(server.desktop.hit_at(&layout, None, [30.5, 6.5])?.is_some());
    let animated = render(
        &mut server.renderer,
        FIRST,
        &server.desktop.draw(&layout)?.items,
    )?;
    // A 1.75 px arc partially covers the first pixel, even with the border on.
    assert!((1..255).contains(&at(&animated, 7, 6)[0]));
    assert_eq!(at(&animated, 30, 6), [0, 0, 0, 255]);
    assert_eq!(at(&animated, 7, 29), [0, 0, 0, 255]);
    assert_eq!(at(&animated, 30, 29), [255; 4]);
    let w = placement(&mut layout.items);
    w.corners.animated = None;

    // A custom border must reach both the toplevel and a peer viewport.
    let shader_path = dir.path().join("border.slang");
    std::fs::write(
        &shader_path,
        "float4 decorate(Decoration d) { return d.edgeDistance() < 2.0 ? float4(0,1,1,1) : 0.0; }",
    )?;
    let shader = server
        .renderer
        .register_shader(&ShaderSource::decoration(&shader_path)?)?;
    let w = placement(&mut layout.items);
    w.outline.as_mut().expect("test outline").shader = shader;
    let other = server
        .desktop
        .insert_viewport(server.desktop.prepare_viewport(
            &server.renderer,
            "peer".into(),
            size,
            ViewportIcon::Remote,
            server.wm.label_style(),
        )?);
    layout.overview = true;
    layout.overview_border.shader = shader;
    let mut peer_camera = layout.render_camera;
    peer_camera.origin[0] += 20;
    let items = server
        .desktop
        .draw_viewport(
            &layout,
            0,
            None::<std::iter::Empty<crate::draw::Cursor<'_>>>,
            |_| (peer_camera, false),
        )?
        .items;
    let custom = render(&mut server.renderer, FIRST, &items)?;
    assert_eq!(at(&custom, 7, 6), [0, 0, 0, 255]);
    assert_eq!(at(&custom, 10, 9), [255, 255, 0, 255]);
    assert_eq!(at(&custom, 60, 63), [255, 255, 0, 255]);
    server.desktop.views.remove(&other);
    layout.overview = false;
    let w = placement(&mut layout.items);
    w.corners = Default::default();
    w.size = previous;
    w.outline = None;
    // A window copy is clipped to its own geometry, independent of the camera.
    let id = server
        .desktop
        .windows()
        .keys()
        .copied()
        .next()
        .expect("test server has a mapped window");
    let (window, size) = server.desktop.draw_window(id, None)?;
    assert_eq!(size, [3, 3]);
    let target = server.offscreen_target(CaptureSource::Window(id.get()), size)?;
    let capture =
        server
            .renderer
            .render_offscreen(&mut Composition::default(), target, &window.items, 0.)?;
    let pixels = capture.as_chunks::<4>().0;
    assert_eq!(pixels[0], [0, 0, 255, 255]);
    assert_eq!(pixels[4], [0, 255, 0, 255]);
    assert_eq!(pixels[7], [255, 0, 0, 255]);

    // A rotated ARGB child covers an updating strip. Region-only commits
    // (including removal) must take effect with the parent, in surface space.
    let region = comp.create_region(&qh, ());
    region.add(0, 0, 1, 2);
    let check = |rt: &Runtime<FixedLayout>, expected: &[[u32; 4]]| -> Result<()> {
        let mut composition = Composition::default();
        let mut items = rt.desktop.draw(&layout)?.items;
        items[0] = DrawItem::new(items[1].rect, Content::Solid([1.; 4]));
        let from = rt
            .renderer
            .prepare(&mut composition, FIRST, &items, None)
            .changes()
            .revision();
        items[0].content = Content::Solid([0., 0., 0., 1.]);
        let frame = rt.renderer.prepare(&mut composition, FIRST, &items, None);
        assert_eq!(frame.changes().damage(Some(from)).rects(), expected);
        Ok(())
    };
    child.set_opaque_region(Some(&region));
    child.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[[11, 10, 15, 18]])?;
    root.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[])?;
    region.subtract(0, 1, 1, 1);
    child.set_opaque_region(Some(&region));
    region.destroy();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[[11, 14, 15, 18]])?;
    child.set_opaque_region(None);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[[11, 10, 15, 18]])?;

    // Two opaque areas together hide the entire tree. Leaving a strip visible
    // must restore inhibition, independently of the render list.
    for left in [0., 12.] {
        layout.items.push(LayoutItem::Guide {
            rect: [left, 0., 12., 48.],
            decoration: Decoration::solid([1.; 4]),
            effect: Default::default(),
        });
    }
    assert!(!server.desktop.inhibitor_visible(&layout, 0, |_| true)?);
    layout.items.pop();
    assert!(server.desktop.inhibitor_visible(&layout, 0, |_| true)?);
    layout.items.pop();

    fn blurs(items: &[DrawItem]) -> impl Iterator<Item = (u16, &[[f32; 4]])> {
        items.iter().filter_map(|item| match &item.content {
            Content::Blur(rects, radius) => Some((*radius, rects.as_ref())),
            _ => None,
        })
    }
    let child_blur = [(32, &[[11., 10., 4., 4.]][..])];
    // Surface effects on a synchronized child wait for its parent, including
    // commits without a new attachment. Destroying the region must not erase it.
    let alpha: WpAlphaModifierV1 =
        registry.bind(client.globals["wp_alpha_modifier_v1"], 1, &qh, ());
    let opacity = alpha.get_surface(&child, &qh, ());
    let effects: ExtBackgroundEffectManagerV1 = registry.bind(
        client.globals["ext_background_effect_manager_v1"],
        1,
        &qh,
        (),
    );
    let effect = effects.get_background_effect(&child, &qh, ());
    let region = comp.create_region(&qh, ());
    region.add(-1, -1, 2, 3);
    region.subtract(0, 1, 1, 1);
    effect.set_blur_region(Some(&region));
    region.destroy();
    opacity.set_multiplier(0);
    child.commit();
    sync(&mut client, &mut server)?;
    assert!(blurs(&server.desktop.draw(&layout)?.items).next().is_none());
    root.commit();
    sync(&mut client, &mut server)?;
    let modified = server.desktop.draw(&layout)?;
    assert_eq!(blurs(&modified.items).collect::<Vec<_>>(), child_blur);
    // A forced window backdrop replaces the child's region. Pausing all blur
    // must preserve both the override and the client's committed state.
    use axial_management::BlurMode::*;
    for (target, mode, expected) in [
        (None, Radius(3), vec![3]),
        (Some(id), Radius(512), vec![512]),
        (None, Off, vec![]),
        (None, On, vec![512]),
        (Some(id), Off, vec![]),
        (Some(id), Auto, vec![3]),
        (None, Auto, vec![32]),
    ] {
        server.desktop.blur.set(target, mode);
        let list = server.desktop.draw(&layout)?;
        let radii: Vec<_> = blurs(&list.items).map(|(radius, _)| radius).collect();
        assert_eq!(radii, expected);
    }
    let image = render(&mut server.renderer, SECOND, &modified.items)?;
    // With the child transparent, the default 32 px kernel reaches beyond
    // the small red parent. Only the requested 4x4 region is blurred.
    let [b, g, r, a] = at(&image, 12, 11);
    assert_eq!([b, g, a], [0, 0, 255]);
    assert!((1..255).contains(&r));
    assert_eq!(at(&image, 10, 11), [0, 0, 255, 255]);
    effect.destroy();
    opacity.destroy();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(blurs(&server.desktop.draw(&layout)?.items).next().is_none());
    // KDE snapshots the region at set_region, and release keeps the committed effect.
    let kde: OrgKdeKwinBlurManager =
        registry.bind(client.globals["org_kde_kwin_blur_manager"], 1, &qh, ());
    let blur = kde.create(&child, &qh, ());
    let region = comp.create_region(&qh, ());
    region.add(0, 0, 1, 1);
    blur.set_region(Some(&region));
    region.destroy();
    blur.commit();
    blur.release();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    let panel = server.desktop.draw(&layout)?;
    assert_eq!(blurs(&panel.items).collect::<Vec<_>>(), child_blur);
    kde.unset(&child);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(blurs(&server.desktop.draw(&layout)?.items).next().is_none());
    // A viewport-only commit crops the rotated child in logical coordinates.
    // Scale the green half to cover both rows without another buffer attach.
    let viewporter: WpViewporter = registry.bind(client.globals["wp_viewporter"], 1, &qh, ());
    let viewport = viewporter.get_viewport(&child, &qh, ());
    viewport.set_source(0., 0., 1., 1.);
    viewport.set_destination(2, 2);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    let cropped = server.desktop.draw(&layout)?;
    let image = render(&mut server.renderer, SECOND, &cropped.items)?;
    assert_eq!(at(&image, 17, 15), [0, 255, 0, 255]);
    assert!(
        server
            .desktop
            .hit_at(&layout, None, [17., 15.])?
            .expect("test point lands within the rendered scene")
            .surface
            .id()
            .protocol_id()
            == child.id().protocol_id()
    );
    // The extended bottom edge must still sample green, not the adjacent
    // blue texel outside the rotated wp_viewport source.
    let w = placement(&mut layout.items);
    w.scale_to_fit = false;
    let image = render(
        &mut server.renderer,
        SECOND,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&image, 17, 17), [0, 255, 0, 255]);
    let w = placement(&mut layout.items);
    w.scale_to_fit = true;
    viewport.destroy();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;

    let single: WpSinglePixelBufferManagerV1 = registry.bind(
        client.globals["wp_single_pixel_buffer_manager_v1"],
        1,
        &qh,
        (),
    );
    let blue = single.create_u32_rgba_buffer(0, 0, u32::MAX, u32::MAX, &qh, ());
    child.attach(Some(&blue), 0, 0);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.releases, 3);
    let image = render(
        &mut server.renderer,
        SECOND,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&image, 12, 11), [255, 0, 0, 255]);
    blue.destroy();
    file.write_all_at(&data[220..228], 220)?;
    child.attach(Some(&pair), 0, 0);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;

    // A WM gesture gets the full relative motion even beyond the output
    // edge. Only forwarded motion updates the cursor and the client.
    server.motion([12., 15.], None, 1)?;
    let delta = [190.25, -44.75];
    let raw = (delta[0], delta[1]).into();
    server.motion(
        [202.25, -29.75],
        Some(smithay::input::pointer::RelativeMotionEvent {
            delta: raw,
            delta_unaccel: raw,
            utime: 2000,
        }),
        2,
    )?;
    sync(&mut client, &mut server)?;
    assert!(client.relative.is_empty());
    server
        .control
        .pointer_relative_motion(&smithay::input::pointer::RelativeMotionEvent {
            delta: (1., 2.).into(),
            delta_unaccel: (3., 4.).into(),
            utime: 3000,
        });
    sync(&mut client, &mut server)?;
    assert_eq!(client.relative, [[1., 2., 3., 4.]]);
    assert_eq!(server.wm.relative_motion, Some(delta));
    assert_eq!(server.desktop.pointer, [12., 15.]);
    let hit = server
        .desktop
        .hit(&layout, None)?
        .expect("test pointer position intersects a window");
    let hit_window = hit.window.expect("subsurface hit belongs to the toplevel");
    assert_eq!(hit.surface.id().protocol_id(), child.id().protocol_id());
    assert_eq!(hit.local, [0.25, 1.25]);
    assert_eq!(server.control.pointer_focus().as_ref(), Some(&hit.surface));
    assert_eq!(
        server.desktop.view(&server.control).size_limits(hit_window),
        Some(axial_management::SizeLimits {
            min: [2, 1],
            max: [i32::MAX as u32, 3]
        })
    );

    // Surface-local coordinates on a magnified subsurface. A button grab
    // preserves focus, but must not authorize an out-of-bounds warp.
    let warp: WpPointerWarpV1 = registry.bind(client.globals["wp_pointer_warp_v1"], 1, &qh, ());
    let serial = client
        .pointer_enter
        .expect("test client must have entered the pointer surface");
    server.button(272, true, 3)?;
    warp.warp_pointer(&child, &pointer, 0.5, 0.5, serial);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.pointer, [13., 12.]);
    warp.warp_pointer(&child, &pointer, 0., 2., serial);
    warp.warp_pointer(&child, &pointer, 0., 1., serial.wrapping_sub(1));
    warp.warp_pointer(&root, &pointer, 1., 1., serial);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.pointer, [13., 12.]);
    let region = comp.create_region(&qh, ());
    region.add(0, 0, 1, 1);
    child.set_input_region(Some(&region));
    child.commit();
    root.commit();
    warp.warp_pointer(&child, &pointer, 0.5, 1.5, serial);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.pointer, [13., 12.]);
    child.set_input_region(None);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    server.button(272, false, 4)?;
    server.motion([12., 15.], None, 5)?;

    // At 7/8 progress both paths give [11, 8, 15, 12], even when neither
    // endpoint fits in f32 with pixel precision. The rotated child starts
    // at (16, 12), scaled by (5, 4).
    for distance in [1 << 27, 0] {
        let w = placement(&mut layout.items);
        layout.render_camera.origin[0] += distance;
        w.transition = Some(WindowTransition {
            from: [39. + 14. * distance as f64, 22., 36., 12.],
            easing: BezierSample {
                t: 0.5,
                y: [1., 1.],
            },
        });
        // A transition never moves the hit target away from its destination.
        server.desktop.pointer = [12., 15.];
        assert!(server.desktop.hit(&layout, None)?.as_ref() == Some(&hit));
        server.desktop.pointer = [88., 58.];
        let animated = server.desktop.draw(&layout)?;
        let pixels = render(&mut server.renderer, FIRST, &animated.items)?;
        let row = &pixels.as_chunks::<4>().0[17 * 96..];
        assert_eq!(row[15..=16], [[0, 0, 255, 255], [255, 0, 0, 255]]);
        assert_eq!(row[20..=21], [[255, 0, 0, 255], [0, 0, 255, 255]]);
        assert_eq!(row[25..=26], [[0, 0, 255, 255], [0, 0, 0, 255]]);
        layout.render_camera.origin[0] -= distance;
    }

    // A new XDG geometry at the same progress must leave the right edge at 26.
    shell.set_window_geometry(0, 0, 4, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    let w = placement(&mut layout.items);
    w.geometry = server
        .desktop
        .view(&server.control)
        .window_geometry(hit_window)
        .expect("mapped window");
    let animated = server.desktop.draw(&layout)?;
    let pixels = render(&mut server.renderer, FIRST, &animated.items)?;
    let row = &pixels.as_chunks::<4>().0[17 * 96..];
    assert_eq!(row[25..=26], [[0, 0, 255, 255], [0, 0, 0, 255]]);
    shell.set_window_geometry(1, 0, 3, 3);
    root.commit();
    sync(&mut client, &mut server)?;

    // A minimizing window remains visible without receiving new clicks.
    let w = placement(&mut layout.items);
    w.geometry = server
        .desktop
        .view(&server.control)
        .window_geometry(hit_window)
        .expect("mapped window");
    w.accepts_input = false;
    w.transition = None;
    server.desktop.pointer = [12., 15.];
    assert!(server.desktop.hit(&layout, None)?.is_none());
    assert!(server.desktop.hit(&layout, Some(&hit.surface))?.as_ref() == Some(&hit));
    let w = placement(&mut layout.items);
    w.accepts_input = true;

    // Guides (including the viewport outline) are never input targets.
    layout.items.push(LayoutItem::Guide {
        rect: [0., 0., 96., 48.],
        decoration: Decoration::solid([1.; 4]),
        effect: Default::default(),
    });
    assert!(server.desktop.hit(&layout, None)?.as_ref() == Some(&hit));
    layout.items.pop();

    let target = |rt: &Runtime<FixedLayout>| {
        let layout = rt.wm.layout(&rt.desktop.view(&rt.control), Instant::now());
        rt.desktop
            .hit(&layout, None)
            .expect("test layout hit testing succeeds")
            .expect("test point intersects a surface")
            .surface
            .id()
            .protocol_id()
    };
    // Switching a top bar from solid to islands changes only its input region.
    // A hole must expose the same client underneath without moving the pointer.
    {
        use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
            Layer, ZwlrLayerShellV1,
        };
        let manager: ZwlrLayerShellV1 =
            registry.bind(client.globals["zwlr_layer_shell_v1"], 1, &qh, ());
        let bar = comp.create_surface(&qh, ());
        let layer = manager.get_layer_surface(&bar, None, Layer::Top, "bar".into(), &qh, ());
        layer.set_anchor(layer_surface::Anchor::Top);
        layer.set_size(96, 24);
        bar.commit();
        sync(&mut client, &mut server)?;
        let viewport = viewporter.get_viewport(&bar, &qh, ());
        viewport.set_destination(96, 24);
        let pixel = single.create_u32_rgba_buffer(0, 0, 0, 0, &qh, ());
        bar.attach(Some(&pixel), 0, 0);
        bar.commit();
        sync(&mut client, &mut server)?;
        assert_eq!(target(&server), bar.id().protocol_id());
        let islands = comp.create_region(&qh, ());
        islands.add(0, 0, 96, 24);
        islands.subtract(8, 0, 16, 24);
        bar.set_input_region(Some(&islands));
        islands.destroy();
        bar.commit();
        sync(&mut client, &mut server)?;
        assert_eq!(target(&server), child.id().protocol_id());
        server.desktop.pointer = [24., 15.];
        assert_eq!(target(&server), bar.id().protocol_id());
        server.desktop.pointer = [12., 15.];
        bar.set_input_region(None);
        bar.commit();
        sync(&mut client, &mut server)?;
        assert_eq!(target(&server), bar.id().protocol_id());
        layer.destroy();
        viewport.destroy();
        bar.destroy();
        pixel.destroy();
        sync(&mut client, &mut server)?;
    }

    // Stacking and position are parent state, even for a desynchronized child.
    role.place_below(&root);
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    let behind = server.desktop.draw(&layout)?;
    let pixels = render(
        &mut server.renderer,
        FIRST,
        &behind.items[..behind.cursor_start.expect("cursor layer")],
    )?;
    // Inspect stacking independently of the pointer shape at this hotspot.
    assert_eq!(at(&pixels, 12, 14), [0, 0, 255, 255]);
    drop(behind);
    role.place_above(&root);
    root.commit();
    role.set_desync();
    role.set_position(8, 1);
    child.offset(100, 50); // ignored for wl_subsurface
    child.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    role.set_sync();
    role.set_position(2, 1);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());

    // A geometry-only change moves the local origin without a new buffer.
    server.desktop.dirty = Damage::empty();
    shell.set_window_geometry(0, 0, 4, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(!server.desktop.dirty.is_empty());
    assert_eq!(target(&server), root.id().protocol_id());
    shell.set_window_geometry(1, 0, 3, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());

    // Change only the child's input region while the pointer stays put.
    server.refresh_pointer(&layout)?;
    server.desktop.dirty = Damage::empty();
    let empty = comp.create_region(&qh, ());
    child.set_input_region(Some(&empty));
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    child.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.dirty.is_empty());
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(!server.desktop.dirty.is_empty());
    server.refresh_pointer(&layout)?;
    let focus = server
        .control
        .pointer_focus()
        .expect("test pointer focus must be established");
    assert_eq!(focus.id().protocol_id(), root.id().protocol_id());

    // Desynchronizing publishes cached changes, but not later pending requests.
    child.set_input_region(None);
    child.commit();
    child.set_input_region(Some(&empty));
    role.set_desync();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    child.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());

    // Cursor offsets change the hotspot for the whole tree, independently
    // of the zoomed window beneath it and of the current cursor buffer.
    let serial = client
        .pointer_enter
        .expect("test client must have entered the pointer surface");
    let shapes: WpCursorShapeManagerV1 =
        registry.bind(client.globals["wp_cursor_shape_manager_v1"], 1, &qh, ());
    let device = shapes.get_pointer(&pointer, &qh, ());
    device.set_shape(serial, Shape::Text);
    sync(&mut client, &mut server)?;
    assert!(matches!(
        server.desktop.cursor,
        smithay::input::pointer::CursorImageStatus::Named(
            smithay::input::pointer::CursorIcon::Text
        )
    ));
    let cursor = comp.create_surface(&qh, ());
    let badge = comp.create_surface(&qh, ());
    let badge_role = subs.get_subsurface(&badge, &cursor, &qh, ());
    badge_role.set_position(0, 1);
    file.write_all_at(&[255, 0, 0, 255, 0, 255, 0, 255], 220)?;
    badge.attach(Some(&pair), 0, 0);
    badge.commit();
    pointer.set_cursor(serial, Some(&cursor), 1, 0);
    cursor.offset(2, -1);
    cursor.attach(Some(&pair), 0, 0);
    cursor.commit();
    sync(&mut client, &mut server)?;
    let mut check_cursor = |rt: &mut Runtime<FixedLayout>, x, y| -> Result<()> {
        let items = rt.desktop.draw(&layout)?.items;
        let pixels = render(&mut rt.renderer, FIRST, &items)?;
        for row in [y, y + 1] {
            assert_eq!(at(&pixels, x, row), [0, 255, 0, 255]);
        }
        Ok(())
    };
    check_cursor(&mut server, 14usize, 14usize)?;
    cursor.attach(None, 0, 0);
    cursor.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.draw(&layout)?.surfaces.normal.len(), 2);
    cursor.attach(Some(&pair), 0, 0);
    cursor.commit();
    sync(&mut client, &mut server)?;
    check_cursor(&mut server, 14, 14)?;
    pointer.set_cursor(serial, Some(&cursor), 0, 0);
    pointer.set_cursor(serial.wrapping_sub(1), None, 0, 0);
    sync(&mut client, &mut server)?;
    check_cursor(&mut server, 13, 15)?;
    pointer.set_cursor(serial, None, 0, 0);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.draw(&layout)?.items.len(), 2);
    pointer.set_cursor(serial, Some(&cursor), 0, 0);
    cursor.destroy();
    badge_role.destroy();
    badge.destroy();
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.draw(&layout)?.items.len(), 3);

    // A key-triggered menu uses the serial actually delivered to this client.
    server.focus(Some(hit_window))?;
    assert_eq!(
        server.desktop.view(&server.control).focused_window,
        Some(hit_window)
    );
    server.control.keyboard_input(
        38_u32.into(),
        smithay::backend::input::KeyState::Pressed,
        11,
    );
    sync(&mut client, &mut server)?;
    // An unrelated render before the request cannot change the menu constraints.
    let mut other = server
        .wm
        .layout(&server.desktop.view(&server.control), Instant::now());
    other.render_camera.origin[0] += 5000;
    server.desktop.draw(&other)?;
    let positioner = xdg.create_positioner(&qh, ());
    positioner.set_size(1, 1);
    positioner.set_anchor_rect(0, 0, 1, 1);
    let menu = comp.create_surface(&qh, ());
    let menu_shell = xdg.get_xdg_surface(&menu, &qh, ());
    let popup = menu_shell.get_popup(Some(&shell), &positioner, &qh, ());
    popup.grab(
        &seat,
        client
            .key_serial
            .expect("test client must have a valid keyboard serial"),
    );
    menu.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.popup_position, Some([9, 5]));
    assert!(server.control.pointer_is_grabbed() && server.control.keyboard_is_grabbed());
    assert_eq!(
        server
            .control
            .keyboard_focus()
            .expect("popup grab must focus the keyboard")
            .id()
            .protocol_id(),
        menu.id().protocol_id()
    );
    popup.destroy();
    menu_shell.destroy();
    menu.destroy();
    sync(&mut client, &mut server)?;
    assert!(!server.control.pointer_is_grabbed() && !server.control.keyboard_is_grabbed());
    assert_eq!(server.control.keyboard_focus(), Some(focus.clone()));
    server.control.keyboard_input(
        38_u32.into(),
        smithay::backend::input::KeyState::Released,
        90,
    );
    sync(&mut client, &mut server)?;
    assert_eq!(
        client.keys,
        [
            (30, wl_keyboard::KeyState::Pressed),
            (30, wl_keyboard::KeyState::Released)
        ]
    );

    let activation: XdgActivationV1 =
        registry.bind(client.globals["xdg_activation_v1"], 1, &qh, ());
    // A tab change can reactivate the focused toplevel. Only a genuine
    // focus change should reach the WM and trigger viewport centering.
    for (valid, focused, count) in [(false, false, 0), (true, true, 0), (true, false, 1)] {
        server.control.keyboard_input(
            38_u32.into(),
            smithay::backend::input::KeyState::Pressed,
            91,
        );
        sync(&mut client, &mut server)?;
        let serial = if valid {
            client
                .key_serial
                .expect("test client must have a valid keyboard serial")
        } else {
            0
        };
        server.control.keyboard_input(
            38_u32.into(),
            smithay::backend::input::KeyState::Released,
            92,
        );
        let token = activation.get_activation_token(&qh, ());
        token.set_serial(serial, &seat);
        token.set_surface(&root);
        token.commit();
        sync(&mut client, &mut server)?;
        let value = client
            .token
            .take()
            .expect("accepted activation token is consumed exactly once");
        if !focused {
            server.control.focus(None);
        }
        activation.activate(value.clone(), &root);
        sync(&mut client, &mut server)?;
        assert_eq!(server.wm.activations, count);
        // Even a no-op consumes the token. Replaying after focus leaves must fail.
        server.control.focus(None);
        activation.activate(value, &root);
        sync(&mut client, &mut server)?;
        assert_eq!(server.wm.activations, count);
        server.control.focus(Some(focus.clone()));
    }

    // Repeated keyboard resizes must accumulate across both unacknowledged
    // configures and the gap between ack and buffer commit.
    server.control.configure(
        server.desktop.toplevel(hit_window)?,
        Some([5, 3]),
        None,
        None,
        Some(true),
    )?;
    server.control.configure(
        server.desktop.toplevel(hit_window)?,
        Some([6, 3]),
        None,
        None,
        Some(false),
    )?;
    assert_eq!(
        server
            .desktop
            .view(&server.control)
            .configured_size(hit_window),
        Some([6, 3])
    );
    sync(&mut client, &mut server)?;
    sync(&mut client, &mut server)?;
    assert_eq!(
        server
            .desktop
            .view(&server.control)
            .configured_size(hit_window),
        Some([6, 3])
    );
    let begin = |server: &mut Runtime<FixedLayout>, surfaces| {
        server
            .control
            .begin_frame(CaptureSource::Physical(0), surfaces);
    };
    begin(&mut server, list.surfaces.clone());
    let pending =
        |control: &WaylandControl| control.pending_callbacks(&list.surfaces).next().is_some();
    let notify = |control: &mut WaylandControl| {
        for s in &list.surfaces.normal {
            control.finish_idle_callbacks(s);
        }
    };
    notify(&mut server.control);
    server.desktop.dirty = Damage::empty();
    root.frame(&qh, 2);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.dirty.is_empty());
    assert_eq!(
        server
            .desktop
            .view(&server.control)
            .configured_size(hit_window),
        None
    );
    // Focus-only configures must not stretch the 3x3 client back to 6x3.
    server.focus(None)?;
    assert_eq!(
        server.desktop.view(&server.control).configured_size(id),
        None
    );
    server.focus(Some(id))?;
    server
        .control
        .finish_frame(0, Some(std::time::Duration::from_millis(123)));
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1]);
    // A window copy cannot consume the callbacks reserved by the physical output.
    server
        .control
        .begin_frame(CaptureSource::Window(id.get()), list.surfaces.clone());
    assert!(pending(&server.control));
    begin(&mut server, list.surfaces.clone());
    server.control.finish_frame(0, None);
    assert!(pending(&server.control));
    begin(&mut server, Default::default());
    server
        .control
        .finish_frame(0, Some(std::time::Duration::from_millis(124)));
    assert!(pending(&server.control));
    begin(&mut server, list.surfaces.clone());
    server
        .control
        .finish_frame(0, Some(std::time::Duration::from_millis(125)));
    notify(&mut server.control);
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2]);

    // An unchanged front can stay on screen even if the back image is stale.
    // Requesting presentation for the same pixels must still reach a real flip.
    let wait_gpu = |renderer: &mut Renderer| -> Result<()> {
        let until = Instant::now() + Duration::from_secs(3);
        while renderer.poll_completion()?.is_none() {
            if Instant::now() > until {
                return Err("GPU timeout".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    };
    let submit = |rt: &mut Runtime<FixedLayout>, target, front| {
        let mut copy = rt
            .control
            .begin_copy(CaptureSource::Physical(0), CapturePass::Display);
        rt.submit_image(&mut copy, target, &list, 0., false, front)
    };
    let [front, back] = TARGETS;
    assert!(submit(&mut server, front, None)?);
    wait_gpu(&mut server.renderer)?;
    assert!(!submit(&mut server, back, Some(Front::Reuse(front)))?);

    // A superseded commit is discarded even if its replacement has no feedback.
    let clock: WpPresentation = registry.bind(client.globals["wp_presentation"], 2, &qh, ());
    clock.feedback(&root, &qh, 1);
    root.commit();
    root.commit();
    clock.feedback(&root, &qh, 2);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(submit(&mut server, back, Some(Front::Reuse(front)))?);
    wait_gpu(&mut server.renderer)?;
    begin(&mut server, list.surfaces.clone());
    server.control.queue_flip(0);
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(126)));
    sync(&mut client, &mut server)?;
    assert_eq!(client.feedback, [(1, None)]);
    server
        .control
        .finish_flip(0, Duration::new(3, 127_123_456), 42);
    sync(&mut client, &mut server)?;
    assert_eq!(client.feedback, [(1, None), (2, Some((127_123_456, 42)))]);
    // A zero thumbnail rate withholds only frame callbacks. Returning to the
    // normal view releases the callback without requiring a new client commit.
    root.frame(&qh, 3);
    clock.feedback(&root, &qh, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    let preview = HashSet::from([list
        .surfaces
        .normal
        .iter()
        .find(|s| server.desktop.id(s) == hit.window)
        .expect("hit window is visible in the preview")
        .clone()]);
    begin(
        &mut server,
        axial_wl::FrameSurfaces {
            previews: preview,
            ..Default::default()
        },
    );
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(3001)));
    sync(&mut client, &mut server)?;
    assert_eq!(client.feedback.last(), Some(&(3, Some((1_000_000, 0)))));
    assert_eq!(client.last_refresh_ns, 16_666_666);
    let mut screens = [Screen::new(MODE, TARGETS)];
    screens[0].dirty = false;
    // Use a slow synthetic clock so the real Wayland round trip is well
    // inside one opportunity even with validation and a busy test host.
    screens[0].clock = schedule::FrameClock::new(1000);
    let start = Instant::now();
    let margin = Duration::from_micros(100);
    screens[0].clock.presented(start);
    let deadline = screens[0]
        .clock
        .opportunity(start, margin)
        .expect("synchronized clock")
        .at;
    assert_eq!(
        server.callbacks(&screens, start, None, true, margin, &[]),
        None
    );
    assert!(pending(&server.control));
    begin(&mut server, list.surfaces.clone());
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(3002)));
    assert_eq!(
        server.callbacks(&screens, start, None, true, margin, &[]),
        None
    );
    assert!(!pending(&server.control));
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2, 3]);

    // A callback-only commit uses the next opportunity even with a flip
    // outstanding. Neither new pixels nor presentation feedback are needed.
    root.frame(&qh, 4);
    root.commit();
    sync(&mut client, &mut server)?;
    screens[0].flip = Some(Flip {
        deadline: Some(deadline + FRAME_TIMEOUT),
        presentation: Some(Presentation {
            timing: None,
            lock: None,
            readback: None,
        }),
    });
    assert_eq!(
        server.callbacks(
            &screens,
            deadline - Duration::from_nanos(1),
            None,
            true,
            margin,
            &[]
        ),
        Some(deadline)
    );
    server.callbacks(&screens, deadline, None, true, margin, &[]);
    screens[0].flip = None;
    assert!(!screens[0].dirty && !pending(&server.control));
    server.callbacks(
        &screens,
        deadline + Duration::from_millis(30),
        None,
        true,
        margin,
        &[],
    );
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2, 3, 4]);
    assert_eq!(client.feedback.len(), 3);

    // Replace the same buffer ID while a submission still samples the old texture.
    server.renderer.render(
        server
            .renderer
            .prepare(&mut Composition::default(), SECOND, &list.items, None),
        0.,
    )?;
    drop(list);
    let released = client.releases;
    root.frame(&qh, 5);
    root.attach(Some(&red), 0, 0);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.releases, released + 1);
    wait_gpu(&mut server.renderer)?;
    let list = server.desktop.draw(&layout)?;
    let pixels = render(&mut server.renderer, FIRST, &list.items)?;
    assert_eq!(at(&pixels, 3, 6), [0, 0, 0, 255]);

    // The first attachment following callback 4 must actually feed the planner.
    // Missing the sample would send callback 5 immediately. Missing its timer
    // would defer it again when the wake arrives beyond image selection.
    begin(&mut server, list.surfaces.clone());
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(3003)));
    server.scheduling.mode = ClientScheduling::Hybrid;
    let next = deadline + 2 * screens[0].clock.period();
    screens[0].clock.presented(next);
    let q = screens[0]
        .clock
        .opportunity(next, margin)
        .expect("next tick")
        .at;
    let timer = server
        .callbacks(&screens, next, None, true, margin, &[])
        .expect("timed response");
    assert!(next < timer && timer <= q - margin);
    assert!(
        server
            .control
            .pending_callbacks(&list.surfaces)
            .next()
            .is_some()
    );
    server.callbacks(&screens, q + margin, None, true, margin, &[]);
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2, 3, 4, 5]);

    // A desynchronized buffer can be ready before the parent adds the child.
    let overlay = comp.create_surface(&qh, ());
    let overlay_role = subs.get_subsurface(&overlay, &root, &qh, ());
    overlay_role.set_desync();
    overlay.attach(Some(&red), 0, 0);
    overlay.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), overlay.id().protocol_id());
    role.place_below(&overlay);
    overlay_role.destroy();
    root.commit(); // The reference surface still exists but is no longer a sibling.
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    let before = server.desktop.draw(&layout)?;
    let pixels = render(&mut server.renderer, FIRST, &before.items)?;
    root.attach(None, 0, 0);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.draw(&layout)?.surfaces.normal.is_empty());

    // The detached tree still renders the same pixels but cannot receive
    // input, frame callbacks or presentation feedback.
    let LayoutItem::Window(w) = layout.items.remove(0) else {
        unreachable!()
    };
    layout.items.push(LayoutItem::Snapshot(
        w,
        server
            .wm
            .closed
            .take()
            .expect("closed window snapshot is available to the layout test"),
    ));
    let after = server.desktop.draw(&layout)?;
    assert!(after.surfaces == Default::default());
    assert!(server.desktop.hit(&layout, None)?.is_none());
    assert_eq!(pixels, render(&mut server.renderer, FIRST, &after.items)?);

    // Remapping requires a fresh configure. Reject a synchronized child whose
    // legal SHM buffer is wider than the physical device can sample.
    client.configured = false;
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(client.configured);
    let wide = tempfile::tempfile()?;
    const WIDTH: i32 = 1 << 20;
    wide.set_len((WIDTH * 4) as u64)?;
    let pool = shm.create_pool(wide.as_fd(), WIDTH * 4, &qh, ());
    let buffer = pool.create_buffer(0, WIDTH, 1, WIDTH * 4, wl_shm::Format::Xrgb8888, &qh, ());
    role.set_sync();
    child.attach(Some(&buffer), 0, 0);
    child.commit();
    sync(&mut client, &mut server)?;
    let rejected = server.desktop.windows()[&id].wl_surface().clone();
    assert_eq!(server.desktop.id(&rejected), Some(id));
    root.attach(Some(&red), 0, 0);
    root.commit();
    conn.flush()?;
    event_loop.dispatch(Some(Duration::from_secs(1)), &mut server)?;
    if let Some(error) = server.error.take() {
        return Err(error);
    }
    assert!(server.desktop.windows().is_empty());
    assert!(server.desktop.id(&rejected).is_none());
    assert!(server.desktop.surfaces.is_empty());
    // The renderer is still usable after the failed allocation.
    render(&mut server.renderer, FIRST, &list.items)?;
    Ok(())
}

#[test]
fn decorations_are_configured_before_surface_even_after_recreation() -> Result<()> {
    use axial_wl::Decorations;
    for (policy, requested, expected) in [
        (
            Decorations::None,
            deco::Mode::ClientSide,
            deco::Mode::ServerSide,
        ),
        (
            Decorations::Client,
            deco::Mode::ServerSide,
            deco::Mode::ClientSide,
        ),
    ] {
        let mut server =
            WaylandControl::new("DP-5-Viewport", MODE, &Default::default(), policy, "seat0")?;
        let mut peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let comp: wl_compositor::WlCompositor = peer.bind(5);
        let xdg: xdg_wm_base::XdgWmBase = peer.bind(3);
        let manager: ZxdgDecorationManagerV1 = peer.bind(1);
        let root = comp.create_surface(&qh, ());
        let shell = xdg.get_xdg_surface(&root, &qh, ());
        let top = shell.get_toplevel(&qh, ());
        for _ in 0..2 {
            let decoration = manager.get_toplevel_decoration(&top, &qh, ());
            decoration.set_mode(requested);
            root.commit();
            peer.conn.flush()?;
            server.dispatch()?;
            while let Some(event) = server.next_event() {
                if let WlEvent::InitialConfigure(top) = event {
                    top.send_configure();
                }
            }
            peer.receive(&mut server)?;
            assert!(peer.events.configured);
            assert_eq!(peer.events.decoration.take(), Some(expected));
            peer.events.configured = false;
            decoration.destroy();
        }
    }
    Ok(())
}

#[test]
fn seat_visibility_and_clipboard_access_do_not_grant_other_privileges() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    server.enable_screencopy(true, &[], None);
    server.add_seat("other", &Default::default())?;
    let app = Peer::connect(&mut server, None)?.events;
    let limited = Peer::connect(&mut server, Some(axial_wl::ClientRole::SingleSeat))?.events;
    assert_eq!(app.seats.len(), 2);
    assert_eq!(limited.seats.len(), 1);
    assert!(
        limited
            .globals
            .keys()
            .all(|name| app.globals.contains_key(name))
    );
    let shell = Peer::connect(&mut server, Some(axial_wl::ClientRole::Shell))?
        .events
        .globals;
    let helper = Peer::connect(&mut server, Some(axial_wl::ClientRole::Clipboard))?
        .events
        .globals;
    for name in [
        "ext_data_control_manager_v1",
        "zwlr_data_control_manager_v1",
    ] {
        assert!(!app.globals.contains_key(name));
        assert!(shell.contains_key(name));
        assert!(helper.contains_key(name));
    }
    for name in ["org_kde_kwin_keystate", "zwlr_foreign_toplevel_manager_v1"] {
        assert!(!app.globals.contains_key(name));
        assert!(shell.contains_key(name));
        assert!(!helper.contains_key(name));
    }
    for globals in [&app.globals, &shell, &helper] {
        assert!(!globals.contains_key("zwlr_screencopy_manager_v1"));
        assert!(!globals.contains_key("ext_image_copy_capture_manager_v1"));
    }
    Ok(())
}

mod foreign {
    use super::*;
    use wayland_protocols::xdg::foreign::zv2::client::{
        zxdg_exported_v2::{self as exported, ZxdgExportedV2},
        zxdg_exporter_v2::ZxdgExporterV2,
        zxdg_imported_v2::{self as imported, ZxdgImportedV2},
        zxdg_importer_v2::ZxdgImporterV2,
    };
    delegate_noop!(Client: ignore ZxdgExporterV2);
    delegate_noop!(Client: ignore ZxdgImporterV2);
    client_event!(ZxdgExportedV2, |s, _, e| {
        if let exported::Event::Handle { handle } = e {
            s.foreign_handle = Some(handle);
        }
    });
    client_event!(ZxdgImportedV2, |s, _, e| {
        if let imported::Event::Destroyed = e {
            s.revoked += 1;
        }
    });

    #[test]
    fn revoking_export_detaches_all_children_in_other_client() -> Result<()> {
        let mut server = test_server("DP-5-Viewport")?;
        let mut owner = Peer::connect(&mut server, None)?;
        let qh = owner.queue.handle();
        let comp: wl_compositor::WlCompositor = owner.bind(5);
        let xdg: xdg_wm_base::XdgWmBase = owner.bind(1);
        let root = comp.create_surface(&qh, ());
        let _parent = xdg.get_xdg_surface(&root, &qh, ()).get_toplevel(&qh, ());
        let exporter: ZxdgExporterV2 = owner.bind(1);
        let export = exporter.export_toplevel(&root, &qh, ());
        owner.sync(&mut server)?;
        let mut other = Peer::connect(&mut server, None)?;
        let qh = other.queue.handle();
        let comp: wl_compositor::WlCompositor = other.bind(5);
        let xdg: xdg_wm_base::XdgWmBase = other.bind(1);
        let importer: ZxdgImporterV2 = other.bind(1);
        let import = importer.import_toplevel(
            owner
                .events
                .foreign_handle
                .take()
                .expect("exported toplevel handle must be available for import"),
            &qh,
            (),
        );
        for _ in 0..2 {
            let child = comp.create_surface(&qh, ());
            xdg.get_xdg_surface(&child, &qh, ()).get_toplevel(&qh, ());
            import.set_parent_of(&child);
        }
        other.conn.flush()?;
        server.dispatch()?;
        let mut tops = std::iter::from_fn(|| server.next_event())
            .filter_map(|e| match e {
                WlEvent::ToplevelCreated(axial_wl::Toplevel::Wayland(top)) => Some(top),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(tops.len(), 3);
        let parent = tops.remove(0);
        assert!(
            tops.iter()
                .all(|t| t.parent().as_ref() == Some(parent.wl_surface()))
        );
        export.destroy();
        owner.conn.flush()?;
        server.dispatch()?;
        other.receive(&mut server)?;
        assert_eq!(other.events.revoked, 1);
        assert!(tops.iter().all(|t| t.parent().is_none()));
        Ok(())
    }
}

mod readback {
    use super::*;
    use wayland_protocols_wlr::screencopy::v1::client::{
        zwlr_screencopy_frame_v1::{self as frame, ZwlrScreencopyFrameV1 as Frame},
        zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1 as Manager,
    };
    delegate_noop!(Client: ignore Manager);
    client_event!(Frame, |client, _, event| {
        match event {
            frame::Event::Ready { .. } => client.copies.push(true),
            frame::Event::Failed => client.copies.push(false),
            _ => {}
        }
    });

    #[test]
    fn readbacks_follow_their_submission_across_shared_slots_and_source_replacement() -> Result<()>
    {
        let mut server = test_server("DP-5-Viewport")?;
        server.enable_screencopy(true, &[], None);
        let mut submit = |id| -> Result<_> {
            server.publish_viewport(id, "virtual", [1, 1]);
            let source = CaptureSource::Virtual(id);
            let (peer, _) = server.viewport_socket(source)?;
            let peer = Peer::from_socket(&mut server, peer.into())?;
            let qh = peer.queue.handle();
            let output = peer.bind(1);
            let manager: Manager = peer.bind(1);
            let shm: wl_shm::WlShm = peer.bind(1);
            let file = tempfile::tempfile()?;
            file.set_len(4)?;
            let pool = shm.create_pool(file.as_fd(), 4, &qh, ());
            let buffer = pool.create_buffer(0, 1, 1, 4, wl_shm::Format::Xrgb8888, &qh, ());
            manager.capture_output(0, &output, &qh, ()).copy(&buffer);
            peer.conn.flush()?;
            server.dispatch()?;
            // A full readback slot must leave the request in the queue. When
            // it becomes free, never satisfy a cursor-free request with a
            // local screenshot that includes the pointer.
            let busy = CapturePass::Offscreen { can_read: false };
            assert!(!server.capture_pending(source, busy, false));
            assert_eq!(server.begin_copy(source, busy).cursor(), None);
            let batch = server.begin_copy(source, CapturePass::Offscreen { can_read: true });
            assert_eq!(batch.cursor(), Some(false));
            assert!(!batch.can_share_local(CapturePass::Offscreen { can_read: true }));
            Ok((batch, peer, file))
        };
        let (a, mut first, fa) = submit(1)?;
        let (b, mut second, fb) = submit(2)?;
        let pixels = [([0, 0, 1, 1], std::borrow::Cow::Owned(vec![1, 2, 3, 4]))];
        server.finish_copy(b, Some(Duration::ZERO), Some(&pixels));
        server.unpublish_viewport(1);
        server.publish_viewport(1, "replacement", [1, 1]);
        server.finish_copy(a, Some(Duration::ZERO), Some(&pixels));
        first.receive(&mut server)?;
        second.receive(&mut server)?;
        assert_eq!(first.events.copies, [false]);
        assert_eq!(second.events.copies, [true]);
        let mut pixel = [0; 4];
        fa.read_exact_at(&mut pixel, 0)?;
        assert_eq!(pixel, [0; 4]);
        fb.read_exact_at(&mut pixel, 0)?;
        assert_eq!(pixel, [1, 2, 3, 4]);
        Ok(())
    }
}

use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1 as Manager,
    ext_session_lock_v1::{self as session_lock, ExtSessionLockV1 as Lock},
};
delegate_noop!(Client: ignore Manager);
client_event!(Lock, |s, _, e| {
    if let session_lock::Event::Locked = e {
        s.lock_confirmed = true;
    }
});

#[test]
fn only_the_confirmed_owner_can_unlock_after_all_outputs_are_covered() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    server.add_output("DP-6-Viewport", MODE)?;
    server.enable_screencopy(true, &[], None);
    let independent = CaptureSource::Virtual(2);
    server.publish_viewport(2, "remote", [800, 600]);
    let _viewer = server.viewport_socket(independent)?;
    let physical = CaptureSource::Physical(0);
    let old = server
        .capture_generation(physical)
        .expect("published output");
    let remote = server
        .capture_generation(independent)
        .expect("published viewport");
    let acquire = |server: &mut WaylandControl| -> Result<_> {
        let peer = Peer::connect(server, None)?;
        let qh = peer.queue.handle();
        let manager: Manager = peer.bind(1);
        let lock = manager.lock(&qh, ());
        peer.conn.flush()?;
        server.dispatch()?;
        Ok((peer, lock))
    };
    let (mut client, owner) = acquire(&mut server)?;
    assert!(server.viewport_socket(CaptureSource::Physical(0)).is_err());
    assert!(server.viewport_socket(CaptureSource::Physical(1)).is_err());
    assert!(server.capture_in_use(independent));
    assert!(server.window_capture_enabled());
    server.publish_viewport(3, "share", [800, 600]);
    let _share = server.viewport_socket(CaptureSource::Virtual(3))?;
    let token = server.lock_id();
    server.covered(0, token.clone());
    server.covered(1, None);
    server.confirm_lock();
    let (other, rejected) = acquire(&mut server)?;
    rejected.unlock_and_destroy();
    other.conn.flush()?;
    server.dispatch()?;
    assert!(server.locked());
    // The first monitor was covered in the previous session only.
    server.suspend_outputs();
    server.covered(1, token.clone());
    server.confirm_lock();
    client.sync(&mut server)?;
    assert!(!client.events.lock_confirmed);
    server.covered(0, token);
    server.confirm_lock();
    client.sync(&mut server)?;
    assert!(client.events.lock_confirmed);
    owner.unlock_and_destroy();
    client.conn.flush()?;
    server.dispatch()?;
    assert!(!server.locked());
    assert!(server.capture_in_use(independent));
    assert!(server.capture_in_use(CaptureSource::Virtual(3)));
    assert!(server.viewport_socket(physical).is_ok());
    assert_ne!(server.capture_generation(physical), Some(old));
    assert_eq!(server.capture_generation(independent), Some(remote));
    drop(acquire(&mut server)?);
    server.dispatch()?;
    assert!(server.locked());
    Ok(())
}

use wayland_protocols_plasma::{
    idle::client::{
        org_kde_kwin_idle::OrgKdeKwinIdle,
        org_kde_kwin_idle_timeout::{self as timer, OrgKdeKwinIdleTimeout},
    },
    keystate::client::org_kde_kwin_keystate::{self as keys, OrgKdeKwinKeystate},
};
delegate_noop!(Client: ignore OrgKdeKwinIdle);
client_event!(OrgKdeKwinIdleTimeout, |s, _, e| {
    s.kde_idle.push(matches!(e, timer::Event::Idle));
});
client_event!(OrgKdeKwinKeystate, |s, _, e| {
    if let keys::Event::StateChanged { key, state } = e
        && key == keys::Key::Numlock as u32
    {
        s.num_lock.push(state == keys::State::Locked as u32);
    }
});

#[test]
fn only_primary_seat_drives_shell_lock_indicators() -> Result<()> {
    use smithay::backend::input::KeyState;

    let mut server = test_server("DP-5-Viewport")?;
    let mut peer = Peer::connect(&mut server, Some(axial_wl::ClientRole::Shell))?;
    let keys: OrgKdeKwinKeystate = peer.bind(4);
    keys.fetchStates();
    peer.conn.flush()?;
    server.dispatch()?;
    let other = server.add_seat("other", &Default::default())?;
    for seat in [other, 0] {
        server.select_seat(seat);
        server.keyboard_input(77u32.into(), KeyState::Pressed, 1);
        server.keyboard_input(77u32.into(), KeyState::Released, 2);
    }
    peer.receive(&mut server)?;
    assert_eq!(peer.events.num_lock, [false, true]);
    Ok(())
}

use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as idle, ExtIdleNotificationV1 as Notification},
    ext_idle_notifier_v1::ExtIdleNotifierV1 as Notifier,
};
delegate_noop!(Client: ignore Notifier);
impl Dispatch<Notification, bool> for Client {
    fn event(
        s: &mut Self,
        _: &Notification,
        e: idle::Event,
        input_only: &bool,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.idle_events
            .push((*input_only, matches!(e, idle::Event::Idled)));
    }
}

#[test]
fn idle_inhibition_does_not_mask_input_only_or_mix_seats() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let seat: wl_seat::WlSeat = peer.bind(5);
    let manager: Notifier = peer.bind(2);
    let kde: OrgKdeKwinIdle = peer.bind(1);
    let timer = kde.get_idle_timeout(&seat, 100, &qh, ());
    let _regular = manager.get_idle_notification(100, &seat, &qh, false);
    let _input = manager.get_input_idle_notification(100, &seat, &qh, true);
    peer.conn.flush()?;
    server.dispatch()?;
    let later = Instant::now() + Duration::from_secs(1);
    assert_eq!(server.idle_deadline(later, true), None);
    let deadline = server
        .idle_deadline(later, false)
        .expect("later activity produces an idle deadline");
    assert_eq!(deadline, later + Duration::from_millis(100));
    server.idle_deadline(deadline, false);
    let other = server.add_seat("other", &Default::default())?;
    server.select_seat(other);
    server.input_activity();
    peer.receive(&mut server)?;
    assert_eq!(peer.events.idle_events, [(true, true), (false, true)]);
    assert_eq!(peer.events.kde_idle, [true]);
    timer.simulate_user_activity();
    peer.sync(&mut server)?;
    assert_eq!(peer.events.kde_idle, [true, false]);
    assert_eq!(peer.events.idle_events.len(), 2);
    server.select_seat(0);
    server.input_activity();
    server.input_activity();
    peer.receive(&mut server)?;
    assert_eq!(
        &peer.events.idle_events[2..],
        [(false, false), (true, false)]
    );
    Ok(())
}

mod output_management {
    use super::*;
    pub(super) use wayland_protocols_wlr::output_management::v1::client::zwlr_output_head_v1::ZwlrOutputHeadV1 as Head;
    use wayland_protocols_wlr::output_management::v1::client::{
        zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1 as Settings,
        zwlr_output_configuration_v1::ZwlrOutputConfigurationV1 as Config,
        zwlr_output_head_v1 as head,
        zwlr_output_manager_v1::{self as manager, ZwlrOutputManagerV1 as Manager},
        zwlr_output_mode_v1::{self as mode, ZwlrOutputModeV1 as Mode},
    };

    impl Dispatch<Manager, ()> for Client {
        wayland_client::event_created_child!(Client, Manager, [manager::EVT_HEAD_OPCODE => (Head, ())]);
        fn event(
            s: &mut Self,
            _: &Manager,
            event: manager::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                manager::Event::Head { head } => s.heads.push(head),
                manager::Event::Done { serial } => s.output_serial = serial,
                _ => {}
            }
        }
    }

    delegate_noop!(Client: ignore Config);
    delegate_noop!(Client: ignore Settings);

    impl Dispatch<Head, ()> for Client {
        wayland_client::event_created_child!(Client, Head, [head::EVT_MODE_OPCODE => (Mode, ())]);
        fn event(
            s: &mut Self,
            h: &Head,
            event: head::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let head::Event::Finished = event {
                s.finished_heads += 1;
                h.release();
            }
        }
    }

    client_event!(Mode, |s, mode, event| {
        if let mode::Event::Finished = event {
            s.finished_modes += 1;
            mode.release();
        }
    });

    #[test]
    fn only_apply_persists_layout_across_reversed_discovery_order() -> Result<()> {
        let dir = tempfile::tempdir()?;

        let file = dir.path().join("outputs.json");
        let saved = r#"{"DP-5-Viewport":[96,0],"DP-6-Viewport":[0,0]}"#;
        std::fs::write(&file, saved)?;
        let mut server = test_server("DP-5-Viewport")?;
        server.enable_output_management(file.clone(), Default::default());
        server.add_output("DP-6-Viewport", MODE)?;
        assert_eq!(
            server.pointer_output(0, [1., 10.], [-5., 10.]),
            (1, [91., 10.])
        );
        let mut peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let manager: Manager = peer.bind(3);
        peer.sync(&mut server)?;
        assert_eq!(peer.events.heads.len(), 2);
        for apply in [false, true] {
            let config = manager.create_configuration(peer.events.output_serial, &qh, ());
            config
                .enable_head(&peer.events.heads[0], &qh, ())
                .set_position(0, 0);
            let head = config.enable_head(&peer.events.heads[1], &qh, ());
            head.set_position(0, -96);
            head.set_transform(wayland_client::protocol::wl_output::Transform::_90);
            head.set_scale(1.);
            head.set_custom_mode(96, 64, 59_997);
            if apply {
                config.apply();
            } else {
                config.test();
            }
            peer.conn.flush()?;
            server.dispatch()?;
            if !apply {
                assert_eq!(std::fs::read_to_string(&file)?, saved);
            }
            assert_eq!(
                server.output_transform(1),
                if apply {
                    OutputTransform::_90
                } else {
                    OutputTransform::Normal
                }
            );
        }
        drop(server);
        let mut server = test_server("DP-6-Viewport")?;
        server.enable_output_management(file, Default::default());
        server.add_output("DP-5-Viewport", MODE)?;
        assert_eq!(
            server.pointer_output(1, [10., 1.], [10., -5.]),
            (0, [10., 91.])
        );
        Ok(())
    }

    #[test]
    fn shell_can_release_finished_modes_and_heads_on_each_disconnect() -> Result<()> {
        let dir = tempfile::tempdir()?;

        let mut server = test_server("DP-5-Viewport")?;
        server.enable_output_management(dir.path().join("outputs.json"), Default::default());
        let mut peer = Peer::connect(&mut server, None)?;
        let _manager: Manager = peer.bind(3);
        for count in 1..=2 {
            peer.conn.flush()?;
            server.dispatch()?;
            server.disconnect_output(0);
            peer.receive(&mut server)?;
            assert_eq!(
                (peer.events.finished_modes, peer.events.finished_heads),
                (count, count)
            );
            peer.sync(&mut server)?;
            server.reconnect_output(0, MODE)?;
        }
        Ok(())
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

#[test]
fn locked_ime_only_forwards_keys_to_independent_seats() -> Result<()> {
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    server.set_seat_source(1, Some(CaptureSource::Virtual(7)));

    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let locks: Manager = peer.bind(1);
    let keyboards = [0, 1].map(|i| {
        let seat: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[i], 5, &qh, ());
        seat.get_keyboard(&qh, ())
    });
    let (_, surface) = peer.commit_surface(&mut server)?;
    let _lock = locks.lock(&qh, ());
    let (fd, size) = peer
        .events
        .keymap
        .take()
        .expect("test client must receive its keymap");
    peer.sync(&mut server)?;
    let imes = [
        virtual_keyboard(&mut server, 0)?,
        virtual_keyboard(&mut server, 1)?,
    ];
    for (i, (ime, vk)) in imes.iter().enumerate() {
        server.select_seat(i);
        server.focus(Some(surface.clone()));
        vk.keymap(1, fd.as_fd(), size);
        vk.key(1, 30, 1);
        vk.key(2, 30, 0);
        ime.flush()?;
    }
    peer.sync(&mut server)?;
    assert!(server.locked());
    assert_eq!(
        peer.events.key_devices,
        [keyboards[1].id().protocol_id(); 2]
    );
    server.set_seat_source(1, None);
    imes[1].1.key(3, 30, 1);
    imes[1].0.flush()?;
    peer.sync(&mut server)?;
    assert_eq!(peer.events.key_devices.len(), 2);
    Ok(())
}

mod text_input {
    use super::*;
    use wayland_protocols::wp::text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3 as TextManager,
        zwp_text_input_v3::{self as text, ZwpTextInputV3 as Text},
    };
    use wayland_protocols_misc::zwp_input_method_v2::client::{
        zwp_input_method_keyboard_grab_v2::{self as grab, ZwpInputMethodKeyboardGrabV2 as Grab},
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as MethodManager,
        zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method},
    };
    client_event!(Grab, |s, _, event| {
        if let grab::Event::Key { key, state, .. } = event {
            s.keys
                .push((key, state.into_result().expect("valid IME key state")));
        }
    });
    delegate_noop!(Client: ignore MethodManager);
    client_event!(Method, |s, _, event| {
        if let method::Event::Done = event {
            s.ime_serial += 1;
        }
    });
    delegate_noop!(Client: ignore TextManager);
    client_event!(Text, |s, _, event| {
        match event {
            text::Event::CommitString { text } => s.text.push((text, 0)),
            text::Event::Done { serial } => {
                if let Some(last) = s.text.last_mut() {
                    last.1 = serial;
                }
            }
            _ => {}
        }
    });

    fn input_method(server: &mut WaylandControl, index: usize) -> Result<(Peer, Method)> {
        let peer = server.input_method_socket(index)?;
        let peer = Peer::from_socket(server, peer.into())?;
        let qh = peer.queue.handle();
        let manager: MethodManager = peer.bind(1);
        let seat: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[0], 5, &qh, ());
        let method = manager.get_input_method(&seat, &qh, ());
        peer.conn.flush()?;
        server.dispatch()?;
        Ok((peer, method))
    }

    #[test]
    fn early_keys_wait_only_for_their_own_activation() -> Result<()> {
        use smithay::backend::input::KeyState;
        use wl_keyboard::KeyState::{Pressed, Released};
        let mut server = test_server("test")?;
        server.add_seat("other", &Default::default())?;
        let (mut rd, rd_method) = input_method(&mut server, 0)?;
        let (mut mcp, mcp_method) = input_method(&mut server, 1)?;
        let mut app = Peer::connect(&mut server, None)?;
        let qh = app.queue.handle();
        let manager: TextManager = app.bind(1);
        let fields = [0, 1].map(|i| {
            let seat: wl_seat::WlSeat = app.registry.bind(app.events.seats[i], 5, &qh, ());
            seat.get_keyboard(&qh, ());
            manager.get_text_input(&seat, &qh, ())
        });
        let (_, surface) = app.commit_surface(&mut server)?;
        let now = Instant::now();
        for (i, field) in fields.iter().enumerate() {
            server.select_seat(i);
            server.focus(Some(surface.clone()));
            server.keyboard_input(49u32.into(), KeyState::Pressed, 1);
            // GTK may reset the input context while processing this enter.
            field.enable();
            field.commit();
            field.disable();
            field.commit();
            field.enable();
            field.commit();
        }
        app.sync(&mut server)?;
        rd.sync(&mut server)?;
        mcp.sync(&mut server)?;
        assert!(app.events.keys.is_empty());
        assert!(server.commit_text("overtake".into()).is_err());

        // The first press arrived before enable, the release after the reply.
        let _grab = mcp_method.grab_keyboard(&mcp.queue.handle(), ());
        mcp_method.commit(mcp.events.ime_serial);
        mcp.sync(&mut server)?;
        server.keyboard_input(49u32.into(), KeyState::Released, 2);
        assert!(server.flush_ime_keys(now).is_some());
        mcp.sync(&mut server)?;
        assert_eq!(mcp.events.keys, [(41, Pressed), (41, Released)]);
        assert!(rd.events.keys.is_empty());

        // A delayed reply from the previous field cannot unlock the next one.
        server.select_seat(0);
        server.focus(None);
        server.focus(Some(surface));
        for state in [KeyState::Pressed, KeyState::Released] {
            server.keyboard_input(38u32.into(), state, 3);
        }
        rd_method.commit(rd.events.ime_serial);
        rd.sync(&mut server)?;
        let end = server.flush_ime_keys(now).expect("new field still waiting");
        // This field never enables an IME. It gets only its own normal keys.
        assert!(server.flush_ime_keys(end).is_none());
        app.sync(&mut server)?;
        assert_eq!(app.events.keys, [(30, Pressed), (30, Released)]);

        // Once enabled, the buffered input belongs to this field only.
        fields[0].enable();
        fields[0].commit();
        app.sync(&mut server)?;
        server.keyboard_input(49u32.into(), KeyState::Pressed, 4);
        fields[0].disable();
        fields[0].commit();
        fields[0].enable();
        fields[0].commit();
        app.sync(&mut server)?;
        assert!(server.flush_ime_keys(now).is_none());
        assert_eq!(app.events.keys.len(), 2);
        Ok(())
    }

    #[test]
    fn ime_grab_lasts_until_its_seat_is_returned() -> Result<()> {
        use axial_wl::RouteChange;
        let mut server = test_server("test")?;
        server.add_seat("reserved", &Default::default())?;
        let grab = |server: &mut WaylandControl, index| -> Result<Connection> {
            let (mut ime, method) = input_method(server, index)?;
            let _grab = method.grab_keyboard(&ime.queue.handle(), ());
            ime.sync(server)?;
            server.select_seat(index);
            assert!(server.any_keyboard_grab());
            Ok(ime.conn)
        };
        let _local = grab(&mut server, 0)?;
        let old = grab(&mut server, 1)?;
        server.release_routes(RouteChange::Viewport);
        assert!(server.any_keyboard_grab());
        server.release_routes(RouteChange::ReturnSeat);
        assert!(!server.any_keyboard_grab());
        server.select_seat(0);
        assert!(server.any_keyboard_grab());
        let _next = grab(&mut server, 1)?;
        old.display()
            .sync(&old.new_event_queue::<Client>().handle(), 0);
        assert!(old.flush().is_err());
        Ok(())
    }

    #[test]
    fn commit_targets_only_the_enabled_field_on_the_selected_seat() -> Result<()> {
        check_field(false, false)?;
        check_field(true, false)?;
        check_field(true, true)
    }

    fn check_field(with_ime: bool, projected: bool) -> Result<()> {
        let mut server = test_server("test")?;
        server.add_seat("other", &Default::default())?;
        let mut ime = if with_ime {
            Some(input_method(&mut server, 1)?)
        } else {
            None
        };
        let mut peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let manager: TextManager = peer.bind(1);
        let wire = if projected { 0 } else { 1 };
        let seat: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[wire], 5, &qh, ());
        let _keyboard = seat.get_keyboard(&qh, ());
        let field = manager.get_text_input(&seat, &qh, ());
        let (_, surface) = peer.commit_surface(&mut server)?;
        server.select_seat(1);
        assert_eq!(server.claim_input(&surface, 0), Ok(projected.then_some(0)));
        server.focus(Some(surface.clone()));
        field.enable();
        peer.sync(&mut server)?;
        assert!(server.commit_text("uncommitted".into()).is_err());
        field.commit();
        peer.sync(&mut server)?;
        server.select_seat(0);
        if !projected {
            server.focus(Some(surface.clone()));
        }
        assert!(server.commit_text("wrong seat".into()).is_err());
        server.select_seat(1);
        if let Some((ime, method)) = &mut ime {
            ime.sync(&mut server)?;
            method.set_preedit_string("あ".into(), 3, 3);
            method.commit(ime.events.ime_serial);
            ime.sync(&mut server)?;
            assert!(server.commit_text("preedit".into()).is_err());
            method.commit_string("亜".into());
            ime.sync(&mut server)?;
            assert!(server.commit_text("pending".into()).is_err());
            method.commit(ime.events.ime_serial);
            ime.sync(&mut server)?;
            peer.sync(&mut server)?;
            assert_eq!(peer.events.text.remove(0).0.as_deref(), Some("亜"));
        }
        let message = "  日本語 A🙂\n  B ";
        server.commit_text(message.into())?;
        field.disable();
        field.commit();
        peer.sync(&mut server)?;
        assert_eq!(peer.events.text, [(Some(message.into()), 1)]);
        assert!(server.commit_text("disabled".into()).is_err());
        if let Some((mut ime, method)) = ime.filter(|_| projected) {
            // A single keyboard can change owners. Its previous IME must not
            // block or write to the new owner's field, even with edits in flight.
            field.enable();
            field.commit();
            peer.sync(&mut server)?;
            method.commit_string("previous field".into());
            method.commit(ime.events.ime_serial);
            method.commit_string("stale".into());
            ime.sync(&mut server)?;
            server.select_seat(0);
            assert_eq!(server.claim_input(&surface, 1), Ok(Some(1)));
            server.focus(Some(surface));
            field.enable();
            field.commit();
            peer.sync(&mut server)?;
            method.commit(ime.events.ime_serial);
            ime.sync(&mut server)?;
            server.commit_text("new owner".into())?;
            peer.sync(&mut server)?;
            assert_eq!(peer.events.text[1..], [(Some("new owner".into()), 4)]);
        }
        Ok(())
    }
}

mod workspace {
    use super::*;
    use wayland_client::protocol::wl_output::WlOutput;
    use wayland_protocols::ext::workspace::v1::client::{
        ext_workspace_group_handle_v1::{self as group, ExtWorkspaceGroupHandleV1 as Group},
        ext_workspace_handle_v1::ExtWorkspaceHandleV1 as Workspace,
        ext_workspace_manager_v1::{self as manager, ExtWorkspaceManagerV1 as Manager},
    };
    use wayland_protocols_plasma::primary_output::v1::client::kde_primary_output_v1::{
        self as primary, KdePrimaryOutputV1 as Primary,
    };

    client_event!(WlOutput, |s, _, event| {
        if let wl_output::Event::Geometry {
            subpixel,
            transform,
            ..
        } = event
        {
            s.output_geometry = Some((
                subpixel.into_result().expect("subpixel"),
                transform.into_result().expect("transform"),
            ));
        }
    });

    #[test]
    fn a_replacement_panel_reports_native_order_separately_from_rotation() -> Result<()> {
        let dir = tempfile::tempdir()?;

        let mut server = test_server("panel")?;
        server.enable_output_management(
            dir.path().join("outputs.json"),
            [("panel".into(), OutputTransform::_90)].into(),
        );
        server.disconnect_output(0);
        server.reconnect_output(
            0,
            OutputMode {
                subpixel: smithay::output::Subpixel::HorizontalBgr,
                ..MODE
            },
        )?;
        let geometry = |server: &mut WaylandControl| -> Result<_> {
            let mut peer = Peer::connect(server, None)?;
            let _: WlOutput = peer.bind(4);
            peer.sync(server)?;
            Ok(peer.events.output_geometry.expect("wl_output.geometry"))
        };
        assert_eq!(
            geometry(&mut server)?,
            (
                wl_output::Subpixel::HorizontalBgr,
                wl_output::Transform::_90
            )
        );
        server.publish_viewport(2, "virtual", [320, 200]);
        assert_eq!(
            geometry(&mut server)?,
            (wl_output::Subpixel::Unknown, wl_output::Transform::Normal)
        );
        Ok(())
    }

    delegate_noop!(Client: ignore Workspace);
    impl Dispatch<Manager, ()> for Client {
        wayland_client::event_created_child!(Client, Manager, [
            manager::EVT_WORKSPACE_GROUP_OPCODE => (Group, ()),
            manager::EVT_WORKSPACE_OPCODE => (Workspace, ())
        ]);
        fn event(
            _: &mut Self,
            _: &Manager,
            _: manager::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    client_event!(Group, |s, _, event| {
        match event {
            group::Event::OutputEnter { .. } => s.workspace_outputs.push(true),
            group::Event::OutputLeave { .. } => s.workspace_outputs.push(false),
            _ => {}
        }
    });
    client_event!(Primary, |s, _, event| {
        if let primary::Event::PrimaryOutput { output_name } = event {
            s.primary_outputs.push(output_name);
        }
    });

    #[test]
    fn binding_a_just_removed_temporary_viewport_keeps_the_client_alive() -> Result<()> {
        let mut server = test_server("test")?;
        server.publish_viewport(2, "temporary", [320, 200]);
        let mut peer = Peer::connect(&mut server, None)?;
        let _output: WlOutput = peer.bind(4);
        server.unpublish_viewport(2);
        peer.sync(&mut server)?;
        Ok(())
    }

    #[test]
    fn binding_order_and_hotplug_keep_world_membership_and_primary_in_sync() -> Result<()> {
        for output_first in [true, false] {
            let mut server = test_server("DP-5-Viewport")?;
            let mut peer = Peer::connect(&mut server, None)?;
            let bind = || peer.bind::<WlOutput>(4);
            if output_first {
                bind();
            }
            let _manager: Manager = peer.bind(1);
            let _primary: Primary = peer.bind(2);
            if !output_first {
                bind();
            }
            peer.conn.flush()?;
            server.dispatch()?;
            server.add_output("DP-6-Viewport", MODE)?;
            server.disconnect_output(0);
            peer.receive(&mut server)?;
            assert_eq!(peer.events.workspace_outputs, [true, false]);
            assert_eq!(
                peer.events
                    .primary_outputs
                    .first()
                    .expect("test client has at least one primary output"),
                "DP-5-Viewport"
            );
            assert_eq!(
                peer.events
                    .primary_outputs
                    .last()
                    .expect("test client has at least one primary output"),
                "DP-6-Viewport"
            );
        }
        Ok(())
    }
}

mod xdg_extras {
    use super::*;
    use smithay::wayland::compositor::with_states;
    use wayland_protocols::xdg::{
        system_bell::v1::client::xdg_system_bell_v1::XdgSystemBellV1 as Bell,
        toplevel_icon::v1::client::{
            xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1 as Manager,
            xdg_toplevel_icon_v1::{self as icon, XdgToplevelIconV1 as Icon},
        },
    };
    delegate_noop!(Client: ignore Bell);
    delegate_noop!(Client: ignore Manager);
    delegate_noop!(Client: ignore Icon);

    #[test]
    fn committed_icon_outlives_its_handle_and_rejects_mutation() -> Result<()> {
        let mut server = test_server("DP-5-Viewport")?;
        let peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let comp: wl_compositor::WlCompositor = peer.bind(5);
        let xdg: xdg_wm_base::XdgWmBase = peer.bind(3);
        let manager: Manager = peer.bind(1);
        let root = comp.create_surface(&qh, ());
        let shell = xdg.get_xdg_surface(&root, &qh, ());
        let top = shell.get_toplevel(&qh, ());
        let icon = manager.create_icon(&qh, ());
        let shm: wl_shm::WlShm = peer.bind(1);
        let file = tempfile::tempfile()?;
        file.set_len(16)?;
        let pool = shm.create_pool(file.as_fd(), 16, &qh, ());
        let buffer = pool.create_buffer(0, 2, 2, 8, wl_shm::Format::Argb8888, &qh, ());
        icon.add_buffer(&buffer, 1);
        icon.set_name("terminal".into());
        manager.set_icon(&top, Some(&icon));
        // Electron destroys both handles in order before the next surface commit.
        icon.destroy();
        buffer.destroy();
        root.commit();
        peer.conn.flush()?;
        server.dispatch()?;
        let surface = std::iter::from_fn(|| server.next_event())
            .find_map(|e| match e {
                WlEvent::ToplevelCreated(t) => Some(t),
                _ => None,
            })
            .expect("icon test creates an XDG toplevel");
        let current = || {
            with_states(surface.wl_surface(), |s| {
                s.cached_state
                    .get::<axial_wl::ToplevelIcon>()
                    .current()
                    .clone()
            })
        };
        assert_eq!(current().name(), Some("terminal"));
        assert_eq!(current().buffers().len(), 1);
        manager.set_icon(&top, None);
        peer.conn.flush()?;
        server.dispatch()?;
        assert_eq!(current().name(), Some("terminal"));
        root.commit();
        peer.conn.flush()?;
        server.dispatch()?;
        assert_eq!(current().name(), None);

        let frozen = manager.create_icon(&qh, ());
        manager.set_icon(&top, Some(&frozen));
        frozen.set_name("late".into());
        peer.expect_error(
            &mut server,
            frozen.id().protocol_id(),
            icon::Error::Immutable as u32,
        )?;
        Ok(())
    }

    #[test]
    fn shared_icon_buffer_must_outlive_every_live_icon() -> Result<()> {
        let mut server = test_server("DP-5-Viewport")?;
        let peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let manager: Manager = peer.bind(1);
        let shm: wl_shm::WlShm = peer.bind(1);
        let file = tempfile::tempfile()?;
        file.set_len(16)?;
        let pool = shm.create_pool(file.as_fd(), 16, &qh, ());
        let buffer = pool.create_buffer(0, 2, 2, 8, wl_shm::Format::Argb8888, &qh, ());
        let first = manager.create_icon(&qh, ());
        let second = manager.create_icon(&qh, ());
        first.add_buffer(&buffer, 1);
        second.add_buffer(&buffer, 1);
        first.destroy();
        buffer.destroy();
        peer.expect_error(
            &mut server,
            second.id().protocol_id(),
            icon::Error::NoBuffer as u32,
        )?;
        Ok(())
    }

    #[test]
    fn bell_burst_emits_one_playback_request() -> Result<()> {
        let mut server = test_server("DP-5-Viewport")?;
        server.enable_system_bell();
        let peer = Peer::connect(&mut server, None)?;
        let bell: Bell = peer.bind(1);
        bell.ring(None);
        bell.ring(None);
        peer.conn.flush()?;
        server.dispatch()?;
        assert!(matches!(server.next_event(), Some(WlEvent::SystemBell)));
        assert!(server.next_event().is_none());
        Ok(())
    }
}
