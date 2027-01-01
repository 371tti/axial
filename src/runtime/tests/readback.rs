use super::*;
use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1 as Sources,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1 as ext_frame,
        ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
    },
};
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

delegate_noop!(Client: ignore Sources);
delegate_noop!(Client: ignore ExtImageCaptureSourceV1);
delegate_noop!(Client: ignore ExtImageCopyCaptureManagerV1);
delegate_noop!(Client: ignore ExtImageCopyCaptureSessionV1);
client_event!(ext_frame::ExtImageCopyCaptureFrameV1, |client, _, event| {
    match event {
        ext_frame::Event::Ready => client.copies.push(true),
        ext_frame::Event::Failed { .. } => client.copies.push(false),
        _ => {}
    }
});

#[test]
fn waiting_frame_receives_damage_after_capture_session_is_destroyed() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    server.enable_screencopy(true, &[], None);
    let source = CaptureSource::Physical(0);
    let (socket, _) = server.viewport_socket(source)?;
    let mut peer = Peer::from_socket(&mut server, socket.into())?;
    let qh = peer.queue.handle();
    let sources: Sources = peer.bind(1);
    let output = sources.create_source(&peer.bind(1), &qh, ());
    let manager: ExtImageCopyCaptureManagerV1 = peer.bind(1);
    let session = manager.create_session(&output, Options::PaintCursors, &qh, ());
    peer.sync(&mut server)?;

    let (w, h) = (MODE.width as i32, MODE.height as i32);
    let shm: wl_shm::WlShm = peer.bind(1);
    let file = tempfile::tempfile()?;
    file.set_len((w * h * 4) as u64)?;
    let pool = shm.create_pool(file.as_fd(), w * h * 4, &qh, ());
    let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, &qh, ());
    let pixels = [(
        [0, 0, MODE.width, MODE.height],
        std::borrow::Cow::Owned(vec![0; (w * h * 4) as usize]),
    )];
    let first = session.create_frame(&qh, ());
    first.attach_buffer(&buffer);
    first.damage_buffer(0, 0, w, h);
    first.capture();
    peer.sync(&mut server)?;
    let batch = server.begin_copy(source, CapturePass::Display);
    server.finish_copy(batch, Some(Duration::ZERO), Some(&pixels));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.copies, [true]);
    first.destroy();

    // Reusing the same buffer leaves this frame waiting for source damage.
    let next = session.create_frame(&qh, ());
    next.attach_buffer(&buffer);
    next.capture();
    session.destroy();
    peer.sync(&mut server)?;
    assert!(server.captures_cursors(source));
    assert!(server.copy_request(source).is_some());
    assert!(!server.capture_pending(source, CapturePass::Display, false));
    server.damage_captures(source, false);
    assert!(server.capture_pending(source, CapturePass::Display, false));
    let batch = server.begin_copy(source, CapturePass::Display);
    server.finish_copy(batch, Some(Duration::from_secs(1)), Some(&pixels));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.copies, [true, true]);
    next.destroy();
    peer.sync(&mut server)?;
    assert!(!server.captures_cursors(source));
    Ok(())
}
