use super::*;

#[test]
fn only_the_private_ime_connection_can_grab_input_and_inject_keys() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    server.add_seat("other", &Default::default())?;
    let panel = server.layer_socket(0, Some(0))?;
    let panel = Peer::from_socket(&mut server, panel.into())?;
    let peer = server.input_method_socket(0)?;
    let ime = Peer::from_socket(&mut server, peer.into())?;
    let app = Peer::connect(&mut server, None)?;
    assert_eq!(app.events.seats.len(), 2);
    assert_eq!(ime.events.seats.len(), 1);
    assert!(
        !ime.events
            .globals
            .contains_key("ext_session_lock_manager_v1")
    );
    assert!(app.events.globals.contains_key("zwp_text_input_manager_v3"));
    for name in [
        "zwp_input_method_manager_v2",
        "zwp_virtual_keyboard_manager_v1",
    ] {
        assert!(ime.events.globals.contains_key(name));
        assert!(!panel.events.globals.contains_key(name));
        assert!(!app.events.globals.contains_key(name));
    }
    Ok(())
}

#[test]
fn handoff_projects_only_single_seat_devices() -> Result<()> {
    use smithay::backend::input::{Axis, KeyState};
    use smithay::input::pointer::AxisFrame;

    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    // Bind both globals, but initially get devices only on the second.
    let first: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[0], 5, &qh, ());
    let second: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[1], 5, &qh, ());
    let second_keyboard = second.get_keyboard(&qh, ());
    let pointer = second.get_pointer(&qh, ());
    let manager: ZwpRelativePointerManagerV1 = peer.bind(1);
    let _relative = manager.get_relative_pointer(&pointer, &qh, ());
    let gestures: ZwpPointerGesturesV1 = peer.bind(3);
    let _hold = gestures.get_hold_gesture(&pointer, &qh, ());
    let warp: WpPointerWarpV1 = peer.bind(1);
    let (window, surface) = peer.commit_surface(&mut server)?;
    let point = |server: &mut WaylandControl| {
        server.pointer_motion([5.; 2], Some((surface.clone(), [3.; 2])), 1, None);
    };
    let key = |server: &mut WaylandControl, code: u32| {
        for state in [KeyState::Pressed, KeyState::Released] {
            server.keyboard_input((code + 8).into(), state, 2);
        }
    };
    server.select_seat(1);
    server.focus(Some(surface.clone()));
    // Enter establishes the local position. Xwayland would add the incoming
    // delta again on the first click if there is no intervening motion.
    let motion = smithay::input::pointer::RelativeMotionEvent {
        delta: (1., 2.).into(),
        delta_unaccel: (3., 4.).into(),
        utime: 1000,
    };
    server.pointer_motion(
        [4., 3.],
        Some((surface.clone(), [2., 1.])),
        1,
        Some(&motion),
    );
    peer.sync(&mut server)?;
    assert!(peer.events.pointer_enter.is_some());
    assert!(peer.events.relative.is_empty());
    server.pointer_motion([5.; 2], Some((surface.clone(), [3.; 2])), 2, Some(&motion));
    peer.sync(&mut server)?;
    assert_eq!(peer.events.relative, [[1., 2., 3., 4.]]);
    peer.events.relative.clear();

    // Handing off an inactive one-shot lock must not consume it.
    let constraints: ZwpPointerConstraintsV1 = peer.bind(1);
    let locked = constraints.lock_pointer(&window, &pointer, None, Lifetime::Oneshot, &qh, ());
    peer.sync(&mut server)?;
    server.pointer_button(272, true, 1);
    server.select_seat(0);
    server.focus(Some(surface.clone()));
    point(&mut server);
    use axial_wl::SharedDevices::{Both, Keyboard, Pointer};
    let owner = |server: &WaylandControl| {
        server
            .client_info(&surface)
            .expect("live client")
            .input_owner
    };
    assert_eq!(server.toplevel_seat(&surface), Some("other"));
    assert_eq!(owner(&server), Some((1, Both)));
    assert!(server.claim_input(&surface, 2).is_err());
    server.select_seat(1);
    server.pointer_button(272, false, 2);
    server.keyboard_input(38u32.into(), KeyState::Pressed, 2);
    server.select_seat(0);
    assert!(server.claim_input(&surface, 3).is_err());
    server.select_seat(1);
    server.keyboard_input(38u32.into(), KeyState::Released, 3);
    peer.sync(&mut server)?;
    peer.events.key_devices.clear();
    peer.events.keys.clear();
    server.select_seat(0);
    // Ctrl on the incoming Seat may be part of the directional focus shortcut.
    server.keyboard_input(37u32.into(), KeyState::Pressed, 4);
    assert_eq!(server.claim_input(&surface, 4), Ok(Some(1)));
    server.keyboard_input(37u32.into(), KeyState::Released, 4);
    peer.sync(&mut server)?;
    peer.events.key_devices.clear();
    peer.events.keys.clear();
    point(&mut server);
    server.pointer_button(272, true, 4);
    server.pointer_button(272, false, 5);
    assert_eq!(server.toplevel_seat(&surface), Some("seat0"));
    assert_eq!(owner(&server), Some((0, Both)));
    server.pointer_axis(AxisFrame::new(6).value(Axis::Vertical, 15.));
    server.select_seat(1);
    point(&mut server);
    assert!(server.pointer_focus().is_none());
    server.pointer_axis(AxisFrame::new(7).value(Axis::Vertical, 15.));
    key(&mut server, 31);
    server.select_seat(0);
    key(&mut server, 30);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.button_states, [true, false, true, false]);
    assert_eq!(peer.events.axis_times, [6]);
    assert_eq!(
        peer.events.key_devices,
        [second_keyboard.id().protocol_id(); 2]
    );
    assert_eq!(peer.events.keys[0].0, 30);

    // An IME returns unconsumed keys via the source virtual keyboard. The
    // app only has a keyboard on the wire seat. The other source is inactive.
    let (fd, size) = peer.events.keymap.as_ref().expect("wire keymap");
    for i in 0..2 {
        let (ime, vk) = virtual_keyboard(&mut server, i)?;
        vk.keymap(1, fd.as_fd(), *size);
        vk.key(8, 40 + i as u32, 1);
        vk.key(9, 40 + i as u32, 0);
        ime.flush()?;
        server.dispatch()?;
    }
    peer.sync(&mut server)?;
    assert_eq!(
        peer.events.key_devices,
        [second_keyboard.id().protocol_id(); 4]
    );
    assert_eq!([peer.events.keys[2].0, peer.events.keys[3].0], [40; 2]);

    let serial = peer
        .events
        .pointer_enter
        .expect("test client must have entered the pointer surface");
    // Both cursor protocols reply on the bound pointer but update only the
    // source Seat. A stale serial must not hide its cursor.
    while server.next_event().is_some() {}
    let shapes: WpCursorShapeManagerV1 = peer.bind(1);
    let device = shapes.get_pointer(&pointer, &qh, ());
    let comp: wl_compositor::WlCompositor = peer.bind(5);
    let cursor = comp.create_surface(&qh, ());
    device.set_shape(serial, Shape::Text);
    pointer.set_cursor(serial, Some(&cursor), 1, 0);
    pointer.set_cursor(serial.wrapping_sub(1), None, 0, 0);
    warp.warp_pointer(&window, &pointer, 1., 1., serial);
    peer.sync(&mut server)?;
    {
        use smithay::input::pointer::{CursorIcon, CursorImageStatus};
        let mut images =
            std::iter::from_fn(|| server.next_event()).filter_map(|event| match event {
                WlEvent::CursorImageChanged(seat, image) => Some((seat, image)),
                _ => None,
            });
        assert!(
            matches!(images.next(), Some((seat, CursorImageStatus::Named(CursorIcon::Text))) if seat == "seat0")
        );
        assert!(
            matches!(images.next(), Some((seat, CursorImageStatus::Surface(s))) if seat == "seat0" && s.id().protocol_id() == cursor.id().protocol_id())
        );
        assert!(images.next().is_none());
    }
    assert!(server.take_pointer_warp().is_none());
    assert_eq!(
        server.constrain_pointer(&surface, [2., 2., 20., 20.], [1.; 2], [5.; 2], [6., 7.]),
        Some([5.; 2])
    );
    assert!(server.pointer_locked_on(&surface));
    let frames = peer.events.pointer_frames;
    server.pointer_relative_motion(&motion);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.relative, [[1., 2., 3., 4.]]);
    assert_eq!(peer.events.pointer_frames, frames + 1);
    server.focus(None);
    assert!(!server.pointer_locked_on(&surface));
    server.focus(Some(surface.clone()));
    locked.destroy();
    warp.warp_pointer(&window, &pointer, 1.5, 2., serial);
    peer.sync(&mut server)?;
    assert_eq!(
        server.take_pointer_warp(),
        Some(("seat0".into(), surface.clone(), [1.5, 2.]))
    );
    server.gesture_hold_begin(8, 2);

    // A late second binding must immediately regain independent input.
    warp.warp_pointer(&window, &pointer, 2., 2., serial);
    let first_keyboard = first.get_keyboard(&qh, ());
    peer.sync(&mut server)?;
    assert!(peer.events.pointer_enter.is_none());
    assert!(server.take_pointer_warp().is_none());
    assert!(matches!(
        peer.events.holds.as_slice(),
        [
            hold::Event::Begin { fingers: 2, .. },
            hold::Event::End { cancelled: 1, .. }
        ]
    ));
    key(&mut server, 32);
    server.select_seat(1);
    server.focus(Some(surface.clone()));
    key(&mut server, 33);
    peer.sync(&mut server)?;
    let a = first_keyboard.id().protocol_id();
    let b = second_keyboard.id().protocol_id();
    assert_eq!(&peer.events.key_devices[4..], &[a, a, b, b]);
    assert_eq!(owner(&server), Some((1, Pointer)));
    // Losing focus invalidates the input serial, not the launcher identity.
    server.focus(None);
    assert_eq!(server.recent_input_seat(std::process::id()), Some(1));
    server.reset_activation();
    assert_ne!(server.recent_input_seat(std::process::id()), Some(1));

    // Only the singleton device is projected. Swap the capabilities on the
    // same connection to exercise retirement of the previous projection too.
    server.select_seat(0);
    for expected in [a, b] {
        assert_eq!(server.claim_input(&surface, 9), Ok(Some(1)));
        server.focus(Some(surface.clone()));
        point(&mut server);
        peer.events.key_devices.clear();
        peer.events.button_states.clear();
        key(&mut server, 34);
        server.pointer_button(272, true, 10);
        server.pointer_button(272, false, 11);
        peer.sync(&mut server)?;
        assert_eq!(peer.events.key_devices, [expected; 2]);
        assert_eq!(peer.events.button_states, [true, false]);
        if expected == a {
            first_keyboard.release();
            first.get_pointer(&qh, ());
            peer.sync(&mut server)?;
            assert_eq!(owner(&server), Some((1, Keyboard)));
        }
    }
    Ok(())
}

#[test]
fn owned_layer_follows_its_source_across_device_changes() -> Result<()> {
    use smithay::backend::input::KeyState;
    use wayland_protocols_wlr::layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
        zwlr_layer_surface_v1::{KeyboardInteractivity, ZwlrLayerSurfaceV1},
    };
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    for devices_first in [true, false] {
        server.select_seat(1);
        let fd = server.layer_socket(0, Some(0))?;
        let mut peer = Peer::from_socket(&mut server, fd.into())?;
        let qh = peer.queue.handle();
        assert_eq!(
            peer.events.seats.len(),
            1,
            "a private panel sees only its owner"
        );
        let owner: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[0], 5, &qh, ());
        let mut keyboard = devices_first.then(|| owner.get_keyboard(&qh, ()));
        let comp: wl_compositor::WlCompositor = peer.bind(5);
        let shell: ZwlrLayerShellV1 = peer.bind(1);
        let window = comp.create_surface(&qh, ());
        let layer: ZwlrLayerSurfaceV1 =
            shell.get_layer_surface(&window, None, Layer::Overlay, "test".into(), &qh, ());
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.set_size(1, 1);
        window.commit();
        peer.sync(&mut server)?;
        let single: WpSinglePixelBufferManagerV1 = peer.bind(1);
        let buffer = single.create_u32_rgba_buffer(0, 0, 0, u32::MAX, &qh, ());
        window.attach(Some(&buffer), 0, 0);
        window.commit();
        peer.sync(&mut server)?;
        let root = server.mapped_layers(0, Some(0))[0].0.wl_surface().clone();
        assert!(axial_wl::accepts_layer_input(&root, 1));
        assert!(!axial_wl::accepts_layer_input(&root, 0));
        let key = |server: &mut WaylandControl| {
            for state in [KeyState::Pressed, KeyState::Released] {
                server.keyboard_input((30 + 8u32).into(), state, 2);
            }
        };
        server.focus(Some(root.clone()));
        let point = |server: &mut WaylandControl| {
            server.pointer_motion([5.; 2], Some((root.clone(), [0.5; 2])), 1, None);
        };
        point(&mut server);
        if !devices_first {
            key(&mut server);
            keyboard = Some(owner.get_keyboard(&qh, ()));
        }
        let keyboard = keyboard.expect("one keyboard");
        let first = keyboard.id().protocol_id();
        let _pointer = owner.get_pointer(&qh, ());
        peer.sync(&mut server)?;
        assert!(peer.events.pointer_enter.is_some());
        server.pointer_button(272, true, 1);
        server.pointer_button(272, false, 2);
        key(&mut server);
        server.select_seat(0);
        assert!(server.claim_input(&root, 1).is_err());
        point(&mut server);
        assert!(server.pointer_focus().is_none());
        server.focus(Some(root.clone()));
        assert!(server.keyboard_focus().is_none());
        key(&mut server);
        peer.sync(&mut server)?;
        assert!(peer.events.pointer_enter.is_some());
        assert_eq!(peer.events.button_states, [true, false]);
        assert_eq!(
            peer.events.key_events,
            [
                (first, "enter"),
                (first, "modifiers"),
                (first, "key"),
                (first, "key")
            ]
        );
        server.select_seat(1);
        peer.events.key_events.clear();
        keyboard.release();
        let next = owner.get_keyboard(&qh, ()).id().protocol_id();
        peer.sync(&mut server)?;
        key(&mut server);
        peer.sync(&mut server)?;
        assert!(peer.events.pointer_enter.is_some());
        assert_eq!(peer.events.button_states, [true, false]);
        assert_eq!(
            peer.events.key_events,
            [
                (next, "enter"),
                (next, "modifiers"),
                (next, "key"),
                (next, "key")
            ]
        );
        server.release_routes(axial_wl::RouteChange::Viewport);
        assert!(server.mapped_layers(0, Some(0)).is_empty());
    }
    Ok(())
}

#[test]
fn detached_launch_requires_a_single_unused_seat_hint() -> Result<()> {
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    server.select_seat(1);
    server.note_launch();
    server.select_seat(0);
    assert_eq!(server.launch_seat(None), Some(1));
    assert_eq!(server.launch_seat(None), None);
    server.note_launch();
    server.select_seat(1);
    server.note_launch();
    assert_eq!(server.launch_seat(None), None);
    server.note_launch();
    assert_eq!(server.launch_seat(Some(1)), Some(1));
    assert_eq!(server.launch_seat(None), None);
    Ok(())
}

#[test]
fn keyboard_advertises_repeat_rate_and_delay_in_wire_order() -> Result<()> {
    // Smithay accepts delay first. Swapping these starts repeating an
    // ordinary tap after 25 ms at 600 keys per second.
    for keyboard in [
        KeyboardConfig::default(),
        KeyboardConfig {
            repeat_rate: 0,
            repeat_delay_ms: 400,
            ..Default::default()
        },
    ] {
        let mut server = WaylandControl::new(
            "DP-5-Viewport",
            MODE,
            &keyboard,
            Default::default(),
            "seat0",
        )?;
        let mut peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let seat: wl_seat::WlSeat = peer.bind(5);
        let _kbd = seat.get_keyboard(&qh, ());
        peer.sync(&mut server)?;
        assert_eq!(
            peer.events.repeat,
            Some((keyboard.repeat_rate, keyboard.repeat_delay_ms))
        );
    }
    Ok(())
}

#[test]
fn seat_visibility_and_clipboard_access_do_not_grant_other_privileges() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    server.enable_screencopy(true, &[], None);
    server.add_seat("other", &Default::default())?;
    let app = Peer::connect(&mut server, None)?.events;
    let limited = Peer::connect(&mut server, Some(axial_wl::ClientRole::SingleSeat))?.events;
    assert_eq!(app.seats.len(), 2);
    assert_eq!(limited.seats.len(), 1);
    assert!(
        limited
            .globals
            .keys()
            .all(|name| app.globals.contains_key(name))
    );
    let shell = Peer::connect(&mut server, Some(axial_wl::ClientRole::Shell))?
        .events
        .globals;
    let helper = Peer::connect(&mut server, Some(axial_wl::ClientRole::Clipboard))?
        .events
        .globals;
    for name in [
        "ext_data_control_manager_v1",
        "zwlr_data_control_manager_v1",
    ] {
        assert!(!app.globals.contains_key(name));
        assert!(shell.contains_key(name));
        assert!(helper.contains_key(name));
    }
    for name in ["org_kde_kwin_keystate", "zwlr_foreign_toplevel_manager_v1"] {
        assert!(!app.globals.contains_key(name));
        assert!(shell.contains_key(name));
        assert!(!helper.contains_key(name));
    }
    for globals in [&app.globals, &shell, &helper] {
        assert!(!globals.contains_key("zwlr_screencopy_manager_v1"));
        assert!(!globals.contains_key("ext_image_copy_capture_manager_v1"));
    }
    Ok(())
}

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn focus_refresh_and_failed_input_keep_each_pointer_on_its_own_seat() -> Result<()> {
    let mut rt = physical_runtime()?;
    rt.register_physical(
        &[
            PhysicalSeat::default(),
            PhysicalSeat {
                name: "other".into(),
                devices: Vec::new(),
            },
        ],
        &KeyboardConfig::default(),
    )?;
    rt.set_pointer([2., 3.]);
    let rejected = rt.with_seat(1, |rt| -> Result<()> {
        rt.refresh_all_focus();
        rt.set_pointer([7., 8.]);
        Err("rejected input".into())
    });
    assert!(rejected.is_err());
    assert_eq!(rt.input_target().1, [2., 3.]);
    assert_eq!(rt.with_seat(1, |rt| rt.input_target().1), [7., 8.]);
    Ok(())
}
