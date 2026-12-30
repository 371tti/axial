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
