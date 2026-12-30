use super::*;

use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1 as Manager,
    ext_session_lock_surface_v1::{self as lock_surface, ExtSessionLockSurfaceV1 as LockSurface},
    ext_session_lock_v1::{self as session_lock, ExtSessionLockV1 as Lock},
};
delegate_noop!(Client: ignore Manager);
client_event!(Lock, |s, _, e| {
    if let session_lock::Event::Locked = e {
        s.lock_confirmed = true;
    }
});

client_event!(LockSurface, |s, _, e| {
    if let lock_surface::Event::Configure { .. } = e {
        s.configured = true;
    }
});

#[test]
fn a_late_lock_request_cannot_claim_a_reconnected_output() -> Result<()> {
    let mut server = test_server("panel")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let compositor: wl_compositor::WlCompositor = peer.bind(5);
    let old: wl_output::WlOutput = peer.bind(4);
    let lock = peer.bind::<Manager>(1).lock(&qh, ());
    peer.sync(&mut server)?;

    // The request crosses global_remove on the wire. The old wl_output stays bound.
    let stale = compositor.create_surface(&qh, ());
    let _old_role = lock.get_lock_surface(&stale, &old, &qh, ());
    server.disconnect_output(0);
    peer.sync(&mut server)?;
    assert!(!peer.events.configured);

    server.reconnect_output(0, MODE)?;
    peer.sync(&mut server)?;
    let current: wl_output::WlOutput = peer.bind(4);
    let surface = compositor.create_surface(&qh, ());
    let _role = lock.get_lock_surface(&surface, &current, &qh, ());
    peer.sync(&mut server)?;
    assert!(peer.events.configured);
    Ok(())
}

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
