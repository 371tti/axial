use super::*;
use wayland_client::protocol::{
    wl_data_device::{self as device, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::WlDataOffer,
    wl_data_source::{self as source, WlDataSource},
};
use wayland_protocols::xdg::toplevel_drag::v1::client::{
    xdg_toplevel_drag_manager_v1::{self as manager, XdgToplevelDragManagerV1 as Manager},
    xdg_toplevel_drag_v1::{self as drag, XdgToplevelDragV1 as Drag},
};

delegate_noop!(Client: ignore Manager);
delegate_noop!(Client: ignore Drag);
delegate_noop!(Client: ignore WlDataDeviceManager);
delegate_noop!(Client: ignore WlDataOffer);
client_event!(WlDataSource, |s, _, event| {
    match event {
        source::Event::Cancelled => s.drag_ends.push("cancelled"),
        source::Event::DndDropPerformed => s.drag_ends.push("dropped"),
        _ => {}
    }
});

impl Dispatch<WlDataDevice, ()> for Client {
    wayland_client::event_created_child!(Client, WlDataDevice, [
        device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())
    ]);
    fn event(
        s: &mut Self,
        _: &WlDataDevice,
        event: device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            device::Event::Enter {
                surface,
                serial,
                id: Some(offer),
                ..
            } => {
                s.drag_target = Some(surface);
                offer.accept(serial, Some("text/plain".into()));
                offer.set_actions(DndAction::Move, DndAction::Move);
            }
            device::Event::Leave => s.drag_target = None,
            _ => {}
        }
    }
}

fn devices(peer: &Peer, index: usize) -> (WlDataDevice, WlDataSource, Manager) {
    let qh = peer.queue.handle();
    let seat: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[index], 5, &qh, ());
    seat.get_pointer(&qh, ());
    let data: WlDataDeviceManager = peer.bind(3);
    let source = data.create_data_source(&qh, ());
    source.offer("text/plain".into());
    source.set_actions(DndAction::Move);
    (data.get_data_device(&seat, &qh, ()), source, peer.bind(1))
}

fn window(peer: &Peer) -> (wl_surface::WlSurface, xdg_toplevel::XdgToplevel) {
    let qh = peer.queue.handle();
    let comp: wl_compositor::WlCompositor = peer.bind(5);
    let xdg: xdg_wm_base::XdgWmBase = peer.bind(3);
    let surface = comp.create_surface(&qh, ());
    let top = xdg.get_xdg_surface(&surface, &qh, ()).get_toplevel(&qh, ());
    (surface, top)
}

#[test]
fn toplevel_drag_rejects_source_reuse_and_invalid_lifetimes() -> Result<()> {
    let mut server = test_server("test")?;
    for case in 0..5 {
        let peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let (device, source, manager) = devices(&peer, 0);
        let (root, top) = window(&peer);
        if case == 0 {
            device.start_drag(Some(&source), &root, None, 0);
        }
        let drag = manager.get_xdg_toplevel_drag(&source, &qh, ());
        let invalid = (manager.id(), manager::Error::InvalidSource as u32);
        let (object, code) = match case {
            0 => invalid,
            1 => {
                manager.get_xdg_toplevel_drag(&source, &qh, ());
                invalid
            }
            2 => {
                device.set_selection(Some(&source), 0);
                invalid
            }
            3 => {
                drag.attach(&top, 0, 0);
                drag.attach(&top, 0, 0);
                (drag.id(), drag::Error::ToplevelAttached as u32)
            }
            _ => {
                let id = drag.id().protocol_id();
                drag.destroy();
                let (object, code) = peer.protocol_error(&mut server)?;
                // libwayland reports 0 after the local proxy has been destroyed.
                assert!(object == id || object == 0);
                assert_eq!(code, drag::Error::OngoingDrag as u32);
                continue;
            }
        };
        peer.expect_error(&mut server, object.protocol_id(), code)?;
    }
    Ok(())
}

#[test]
fn toplevel_drag_is_bound_to_the_press_and_ends_on_seat_reset_or_disconnect() -> Result<()> {
    use nix::sys::socket::{Shutdown, shutdown};
    use std::os::fd::AsRawFd;

    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let (device, source, manager) = devices(&peer, 1);
    let (wrong, stale, _) = devices(&peer, 0);
    let (origin, surface) = peer.commit_surface(&mut server)?;
    let (_, top) = window(&peer);
    server.select_seat(1);
    server.pointer_motion([4.; 2], Some((surface, [4.; 2])), 1, None);
    server.pointer_button(0x110, true, 2);
    peer.sync(&mut server)?;
    let serial = peer.events.button_serial;
    let denied = manager.get_xdg_toplevel_drag(&stale, &qh, ());
    denied.attach(&top, 1, 2);
    wrong.start_drag(Some(&stale), &origin, None, serial);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.drag_ends, ["cancelled"]);
    denied.destroy();
    let drag = manager.get_xdg_toplevel_drag(&source, &qh, ());
    manager.destroy();
    drag.attach(&top, 3, 4);
    device.start_drag(Some(&source), &origin, None, serial);
    peer.sync(&mut server)?;
    assert_eq!(server.dragged_toplevel().map(|(_, p)| p), Some([3, 4]));
    server.select_seat(0);
    assert!(server.dragged_toplevel().is_none());
    // A simultaneous drag on another connection must release only its own grab.
    {
        let mut other = Peer::connect(&mut server, None)?;
        let (device, source, manager) = devices(&other, 0);
        let (origin, surface) = other.commit_surface(&mut server)?;
        let (_, top) = window(&other);
        server.pointer_motion([8.; 2], Some((surface, [8.; 2])), 3, None);
        server.pointer_button(0x110, true, 4);
        other.sync(&mut server)?;
        let drag = manager.get_xdg_toplevel_drag(&source, &other.queue.handle(), ());
        drag.attach(&top, 7, 8);
        device.start_drag(Some(&source), &origin, None, other.events.button_serial);
        other.sync(&mut server)?;
        assert_eq!(server.dragged_toplevel().map(|(_, p)| p), Some([7, 8]));
        // A concurrent fork can keep a copy of the socket open until exec.
        shutdown(other.conn.as_fd().as_raw_fd(), Shutdown::Both)?;
    }
    server.dispatch()?;
    assert!(!server.pointer_is_grabbed());
    assert!(server.dragged_toplevel().is_none());
    server.pointer_button(0x110, false, 5);
    server.select_seat(1);
    assert_eq!(server.dragged_toplevel().map(|(_, p)| p), Some([3, 4]));
    top.destroy();
    let (_, second) = window(&peer);
    drag.attach(&second, 5, 6);
    peer.sync(&mut server)?;
    assert_eq!(server.dragged_toplevel().map(|(_, p)| p), Some([5, 6]));
    server.release_grabs(6);
    server.pointer_button(0x110, false, 7);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.drag_ends, ["cancelled", "cancelled"]);
    assert!(server.dragged_toplevel().is_none());
    drag.destroy();
    peer.sync(&mut server)
}

#[test]
fn projected_drag_uses_the_source_grab_and_the_clients_data_device() -> Result<()> {
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    let mut peer = Peer::connect(&mut server, None)?;
    // Chromium binds one pointer and data device even when another Seat takes over.
    let (device, source, manager) = devices(&peer, 0);
    let (origin, surface) = peer.commit_surface(&mut server)?;
    server.select_seat(1);
    assert_eq!(server.claim_input(&surface, 1), Ok(Some(0)));
    server.pointer_motion([4.; 2], Some((surface.clone(), [4.; 2])), 1, None);
    server.pointer_button(0x110, true, 2);
    peer.sync(&mut server)?;
    let drag = manager.get_xdg_toplevel_drag(&source, &peer.queue.handle(), ());
    device.start_drag(Some(&source), &origin, None, peer.events.button_serial);
    let (_, top) = window(&peer);
    drag.attach(&top, 3, 2);
    peer.sync(&mut server)?;
    assert!(server.dragged_toplevel().is_some());
    server.pointer_motion([9.; 2], Some((surface, [9.; 2])), 3, None);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.drag_target, Some(origin));
    peer.sync(&mut server)?;
    server.pointer_button(0x110, false, 4);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.drag_ends, ["dropped"]);
    assert!(peer.events.drag_target.is_none());
    Ok(())
}

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn detached_tab_tracks_the_pointer_and_drops_on_the_window_below() -> Result<()> {
    let config = axial_config::Config {
        grid: [1; 2],
        initial_size: [axial_management::Length::Full; 2],
        animation: axial_config::AnimationConfig {
            duration_ms: 0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut server = Runtime::new(
        crate::config::apply(&config, &mut Options::default())?.wm,
        Renderer::new(MODE.width, MODE.height, None)?,
        axial_management::Rect::new([0; 2], [MODE.width, MODE.height])
            .expect("valid test viewport"),
        ViewportIcon::Virtual,
        test_server("test")?,
        Input::new(600, 25),
        Clients::new("test".into(), SigSet::thread_get_mask()?, None),
    )?;
    let mut peer = Peer::connect(&mut server.control, None)?;
    let qh = peer.queue.handle();
    let (device, source, manager) = devices(&peer, 0);
    let shm: wl_shm::WlShm = peer.bind(1);
    let file = tempfile::tempfile()?;
    file.set_len(96 * 64 * 4)?;
    let pool = shm.create_pool(file.as_fd(), 96 * 64 * 4, &qh, ());
    let buffer = pool.create_buffer(0, 96, 64, 96 * 4, wl_shm::Format::Argb8888, &qh, ());
    let map =
        |peer: &mut Peer, server: &mut Runtime<_>, root: &wl_surface::WlSurface| -> Result<()> {
            root.commit();
            peer.sync(&mut server.control)?;
            server.drain_wayland()?;
            peer.sync(&mut server.control)?;
            root.attach(Some(&buffer), 0, 0);
            root.commit();
            peer.sync(&mut server.control)?;
            server.drain_wayland()?;
            peer.sync(&mut server.control)
        };
    let (origin, _top) = window(&peer);
    map(&mut peer, &mut server, &origin)?;
    server.motion([16., 14.], None, 1)?;
    server.button(0x110, true, 2)?;
    peer.sync(&mut server.control)?;
    let drag = manager.get_xdg_toplevel_drag(&source, &qh, ());
    device.start_drag(Some(&source), &origin, None, peer.events.button_serial);
    peer.sync(&mut server.control)?;
    let (tab, top) = window(&peer);
    drag.attach(&top, 6, 4);
    map(&mut peer, &mut server, &tab)?;
    let position = |wm: &axial_wm::AxialWm<crate::Snapshot>| {
        let (_, rect, _) = wm.placements().last().expect("mapped tab");
        wm.camera(0)
            .screen_position([rect.origin()[0], rect.end()[1]], [0.; 2])
    };
    assert_eq!(position(&server.wm), [10., 10.]);
    server.motion([36., 26.], None, 3)?;
    assert_eq!(position(&server.wm), [30., 22.]);
    peer.sync(&mut server.control)?;
    assert_eq!(peer.events.drag_target.as_ref(), Some(&origin));

    // Dock the tab without ending the transfer, then detach it again.
    tab.attach(None, 0, 0);
    tab.commit();
    peer.sync(&mut server.control)?;
    server.drain_wayland()?;
    assert!(server.control.dragged_toplevel().is_none());
    let (other, second) = window(&peer);
    drag.attach(&second, 3, 2);
    map(&mut peer, &mut server, &other)?;
    assert_eq!(position(&server.wm), [33., 24.]);
    server.button(0x110, false, 4)?;
    peer.sync(&mut server.control)?;
    assert_eq!(peer.events.drag_ends, ["dropped"]);
    drag.destroy();
    peer.sync(&mut server.control)?;
    server.motion([60., 30.], None, 5)?;
    assert_eq!(position(&server.wm), [33., 24.]);

    // Dropping on empty space ends the move even though no client accepts data.
    origin.attach(None, 0, 0);
    origin.commit();
    peer.sync(&mut server.control)?;
    server.drain_wayland()?;
    server.button(0x110, true, 6)?;
    peer.sync(&mut server.control)?;
    let data: WlDataDeviceManager = peer.bind(3);
    let next = data.create_data_source(&qh, ());
    next.offer("text/plain".into());
    next.set_actions(DndAction::Move);
    let drag = manager.get_xdg_toplevel_drag(&next, &qh, ());
    drag.attach(&second, 27, 6);
    device.start_drag(Some(&next), &other, None, peer.events.button_serial);
    peer.sync(&mut server.control)?;
    server.drain_wayland()?;
    server.motion([37., 16.], None, 7)?;
    server.button(0x110, false, 8)?;
    peer.sync(&mut server.control)?;
    assert_eq!(position(&server.wm), [10., 10.]);
    assert_eq!(peer.events.drag_ends, ["dropped", "dropped", "cancelled"]);
    Ok(())
}
