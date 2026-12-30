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
