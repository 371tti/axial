use super::*;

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
