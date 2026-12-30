use super::*;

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
