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
