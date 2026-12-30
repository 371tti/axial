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
fn readbacks_follow_their_submission_across_shared_slots_and_source_replacement() -> Result<()> {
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
