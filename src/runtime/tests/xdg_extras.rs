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
