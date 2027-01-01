use super::*;

#[test]
fn frame_callbacks_do_not_consume_presentation_feedback() -> Result<()> {
    let mut server = WaylandControl::new(
        "presentation",
        OutputMode::new(96, 64, 165_000),
        &Default::default(),
        Default::default(),
        "seat0",
    )?;
    let mut peer = Peer::connect(&mut server, None)?;
    let (window, surface) = peer.commit_surface(&mut server)?;
    let clock: WpPresentation = peer.bind(2);
    let qh = peer.queue.handle();
    let visible = visible_surface(&surface);
    let begin = |server: &mut WaylandControl| {
        server.begin_frame(CaptureSource::Physical(0), visible.clone());
    };

    // A callback alone cannot tell the client when the frame was presented.
    server.unchanged(&visible);
    window.frame(&qh, 1);
    clock.feedback(&window, &qh, 1);
    window.commit();
    peer.sync(&mut server)?;
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1]);
    assert!(peer.events.feedback.is_empty());

    begin(&mut server);
    server.finish_frame(0, Some(Duration::from_nanos(6_060_606)));
    peer.sync(&mut server)?;
    assert!(matches!(
        peer.events.feedback.as_slice(),
        [(1, Some((6_060_606, _)))]
    ));
    assert_eq!(peer.events.last_refresh_ns, 6_060_606);

    window.frame(&qh, 2);
    clock.feedback(&window, &qh, 2);
    window.commit();
    peer.sync(&mut server)?;
    begin(&mut server);
    server.queue_flip(0);
    // A revoked flip must leave presentation feedback for the same image,
    // even if the output is restored with exactly the same mode.
    server.cancel_flip(0);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1]);
    assert_eq!(peer.events.feedback.len(), 1);
    begin(&mut server);
    server.queue_flip(0);
    server.finish_flip(0, Duration::from_nanos(12_121_212), 42);
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1, 2]);
    assert_eq!(peer.events.feedback[1..], [(2, Some((12_121_212, 42)))]);
    assert_eq!(peer.events.last_refresh_ns, 6_060_606);

    // v1 cannot encode a variable cadence. An on-demand viewport has
    // no clock even when it is published with a nominal output mode.
    let legacy: WpPresentation = peer.bind(1);
    legacy.feedback(&window, &qh, 3);
    window.commit();
    peer.sync(&mut server)?;
    begin(&mut server);
    server.finish_frame(0, Some(Duration::from_millis(30)));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.feedback[2], (3, Some((30_000_000, 0))));
    assert_eq!(peer.events.last_refresh_ns, 0);

    server.publish_viewport(1, "shared", [96, 64]);
    clock.feedback(&window, &qh, 4);
    window.commit();
    peer.sync(&mut server)?;
    // A copy cannot claim feedback until the surface leaves the display.
    server.begin_frame(CaptureSource::Virtual(1), visible.clone());
    server.finish_frame(0, Some(Duration::from_millis(40)));
    assert!(visible.presentation_requested());
    server.begin_frame(CaptureSource::Physical(0), Default::default());
    server.finish_frame(0, Some(Duration::from_millis(45)));
    server.begin_frame(CaptureSource::Virtual(1), visible);
    server.finish_frame(0, Some(Duration::from_millis(50)));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.feedback[3], (4, Some((50_000_000, 0))));
    assert_eq!(peer.events.last_refresh_ns, 0);
    Ok(())
}

#[test]
fn reverse_flips_cannot_consume_callbacks_for_a_newer_image() -> Result<()> {
    let mut server = test_server("slow")?;
    server.add_output("fast", OutputMode::new(96, 64, 165_000))?;
    let mut peer = Peer::connect(&mut server, None)?;
    let (window, surface) = peer.commit_surface(&mut server)?;
    let visible = visible_surface(&surface);
    let clock: WpPresentation = peer.bind(2);
    let qh = peer.queue.handle();
    let mut commit = |server: &mut WaylandControl, id| {
        window.offset(1, 0);
        window.frame(&qh, id);
        window.commit();
        peer.sync(server)
    };
    for output in [0, 1] {
        let id = output as u32 + 1;
        clock.feedback(&window, &qh, id);
        commit(&mut server, id)?;
        server.begin_frame(CaptureSource::Physical(output), visible.clone());
        server.queue_flip(output);
    }
    commit(&mut server, 3)?;
    for output in [1, 0] {
        server.finish_flip(output, Duration::from_millis(20), 1);
        server.finish_idle_callbacks(&surface);
    }
    peer.sync(&mut server)?;
    assert!(matches!(
        peer.events.feedback.as_slice(),
        [(2, Some(_)), (1, Some(_))]
    ));
    assert_eq!(peer.events.frames, [1, 2]);
    assert!(server.callback_pending(&surface));
    server.unchanged(&visible);
    server.finish_idle_callbacks(&surface);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.frames, [1, 2, 3]);
    Ok(())
}

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn completion_before_the_ping_wins_over_the_watchdog() -> Result<()> {
    let mut rt = physical_runtime()?;
    let (ping, received) = std::sync::mpsc::channel();
    rt.renderer
        .notify_completion(move || ping.send(()).expect("watchdog receiver"))?;
    let mut scene = Composition::default();
    let frame = rt.renderer.prepare(&mut scene, TARGETS[0], &[], None);
    rt.renderer.render(frame, 0.)?;
    let started = Instant::now();
    let deadline = started + FRAME_TIMEOUT;
    let mut gpu = Some(Submission {
        started,
        deadline,
        copy: rt
            .control
            .begin_copy(CaptureSource::Physical(0), CapturePass::Display),
        lock: None,
        revoked: false,
        measure: None,
    });
    // The waiter has sent the result, but calloop has not dispatched the ping.
    received.recv_timeout(FRAME_TIMEOUT)?;
    let mut screens = [Screen::new(MODE, TARGETS)];
    // A pause and resume after submission cannot make this image publishable again.
    rt.revalidate_frames(&mut gpu, &mut screens, None, false);
    rt.revalidate_frames(&mut gpu, &mut screens, None, true);
    let (job, done) = rt
        .poll_submission(&mut gpu, deadline, false)?
        .expect("retire on deadline");
    assert!(job.revoked);
    assert_eq!(done.target, TARGETS[0]);
    assert!(rt.poll_submission(&mut gpu, deadline, true)?.is_none());
    assert!(rt.renderer.in_flight().is_none());
    Ok(())
}

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn same_size_viewports_keep_independent_pixels_and_damage() -> Result<()> {
    let mut other_state = Composition::default();
    let mut source_state = Composition::default();
    let size = [MODE.width, MODE.height];
    let mut server = physical_runtime()?;
    server.renderer.enable_timing()?;
    let red = [DrawItem::new(
        [0., 0., 2., 2.],
        Content::Solid([1., 0., 0., 1.]),
    )];
    // Hotplug between two remote views. Output indices and viewport IDs
    // diverge, and locking must hide both displays without hiding the peers.
    let mut add = |name: &str, icon| -> Result<_> {
        let view = server.desktop.prepare_viewport(
            &server.renderer,
            name.into(),
            size,
            icon,
            server.wm.label_style(),
        )?;
        Ok(if matches!(icon, ViewportIcon::Physical) {
            server.desktop.insert_output(view)
        } else {
            server.desktop.insert_viewport(view)
        })
    };
    let left = add("left", ViewportIcon::Remote)?;
    let output = add("DP-6", ViewportIcon::Physical)?;
    let right = add("right", ViewportIcon::Remote)?;
    assert_eq!(
        server.desktop.capture_source(output),
        CaptureSource::Physical(1)
    );
    assert!(
        server
            .desktop
            .accessible_views(true)
            .map(|(id, _)| id)
            .eq([left, right])
    );
    let a = server.desktop.capture_source(left);
    let b = server.desktop.capture_source(right);
    let first = server.offscreen_target(a, size)?;
    let original = server
        .renderer
        .render_offscreen(&mut source_state, first, &red, 0.)?;
    let other = server.offscreen_target(b, size)?;
    assert_ne!(first, other);
    let blank = server
        .renderer
        .render_offscreen(&mut other_state, other, &[], 0.)?;
    assert!(original != blank);

    let mut resume = |server: &mut Runtime<FixedLayout>, expected_pixels| -> Result<()> {
        let target = server.offscreen_target(a, size)?;
        let pixels = server
            .renderer
            .render_offscreen(&mut source_state, target, &red, 0.)?;
        assert!(pixels == original);
        let timing = server.renderer.timing().expect("timing enabled");
        assert_eq!(timing.redraw_pixels, expected_pixels);
        Ok(())
    };
    resume(&mut server, 0)?;
    // Returning to a previous size must start from an invalidated image.
    server.offscreen_target(a, [8, 8])?;
    resume(&mut server, u64::from(size[0]) * u64::from(size[1]))?;
    Ok(())
}
