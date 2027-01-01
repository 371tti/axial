use super::*;
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3 as TextManager,
    zwp_text_input_v3::{self as text, ZwpTextInputV3 as Text},
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_keyboard_grab_v2::{self as grab, ZwpInputMethodKeyboardGrabV2 as Grab},
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as MethodManager,
    zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method},
    zwp_input_popup_surface_v2::ZwpInputPopupSurfaceV2 as Popup,
};
delegate_noop!(Client: ignore Popup);
client_event!(Grab, |s, _, event| {
    if let grab::Event::Key { key, state, .. } = event {
        s.keys
            .push((key, state.into_result().expect("valid IME key state")));
    }
});
delegate_noop!(Client: ignore MethodManager);
client_event!(Method, |s, _, event| {
    if let method::Event::Done = event {
        s.ime_serial += 1;
    }
});
delegate_noop!(Client: ignore TextManager);
client_event!(Text, |s, _, event| {
    match event {
        text::Event::CommitString { text } => s.text.push((text, 0)),
        text::Event::Done { serial } => {
            if let Some(last) = s.text.last_mut() {
                last.1 = serial;
            }
        }
        _ => {}
    }
});

fn input_method(server: &mut WaylandControl, index: usize) -> Result<(Peer, Method)> {
    let peer = server.input_method_socket(index)?;
    let peer = Peer::from_socket(server, peer.into())?;
    let qh = peer.queue.handle();
    let manager: MethodManager = peer.bind(1);
    let seat: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[0], 5, &qh, ());
    let method = manager.get_input_method(&seat, &qh, ());
    peer.conn.flush()?;
    server.dispatch()?;
    Ok((peer, method))
}

#[test]
fn unavailable_method_cannot_grab_or_displace_its_replacement() -> Result<()> {
    let mut server = test_server("test")?;
    let (mut peer, active) = input_method(&mut server, 0)?;
    let qh = peer.queue.handle();
    let manager: MethodManager = peer.bind(1);
    let seat: wl_seat::WlSeat = peer.bind(5);
    let comp: wl_compositor::WlCompositor = peer.bind(5);
    let surface = comp.create_surface(&qh, ());

    // Both requests are already queued when the second method gets unavailable.
    let extra = manager.get_input_method(&seat, &qh, ());
    let grab = extra.grab_keyboard(&qh, ());
    let popup = extra.get_input_popup_surface(&surface, &qh, ());
    peer.sync(&mut server)?;
    assert!(!server.any_keyboard_grab());
    grab.release();
    popup.destroy();
    active.destroy();
    peer.sync(&mut server)?;

    // The active ID can be reused while the higher, inert ID is still alive.
    let replacement = manager.get_input_method(&seat, &qh, ());
    peer.sync(&mut server)?;
    replacement.destroy();
    peer.sync(&mut server)?;
    let next = manager.get_input_method(&seat, &qh, ());
    let _grab = next.grab_keyboard(&qh, ());
    peer.sync(&mut server)?;
    assert!(server.any_keyboard_grab());
    Ok(())
}

#[test]
fn early_keys_wait_only_for_their_own_activation() -> Result<()> {
    use smithay::backend::input::KeyState;
    use wl_keyboard::KeyState::{Pressed, Released};
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    let (mut rd, rd_method) = input_method(&mut server, 0)?;
    let (mut mcp, mcp_method) = input_method(&mut server, 1)?;
    let mut app = Peer::connect(&mut server, None)?;
    let qh = app.queue.handle();
    let manager: TextManager = app.bind(1);
    let fields = [0, 1].map(|i| {
        let seat: wl_seat::WlSeat = app.registry.bind(app.events.seats[i], 5, &qh, ());
        seat.get_keyboard(&qh, ());
        manager.get_text_input(&seat, &qh, ())
    });
    let (_, surface) = app.commit_surface(&mut server)?;
    let now = Instant::now();
    for (i, field) in fields.iter().enumerate() {
        server.select_seat(i);
        server.focus(Some(surface.clone()));
        server.keyboard_input(49u32.into(), KeyState::Pressed, 1);
        // GTK may reset the input context while processing this enter.
        field.enable();
        field.commit();
        field.disable();
        field.commit();
        field.enable();
        field.commit();
    }
    app.sync(&mut server)?;
    rd.sync(&mut server)?;
    mcp.sync(&mut server)?;
    assert!(app.events.keys.is_empty());
    assert!(server.commit_text("overtake".into()).is_err());

    // The first press arrived before enable, the release after the reply.
    let _grab = mcp_method.grab_keyboard(&mcp.queue.handle(), ());
    mcp_method.commit(mcp.events.ime_serial);
    mcp.sync(&mut server)?;
    server.keyboard_input(49u32.into(), KeyState::Released, 2);
    assert!(server.flush_ime_keys(now).is_some());
    mcp.sync(&mut server)?;
    assert_eq!(mcp.events.keys, [(41, Pressed), (41, Released)]);
    assert!(rd.events.keys.is_empty());

    // A delayed reply from the previous field cannot unlock the next one.
    server.select_seat(0);
    server.focus(None);
    server.focus(Some(surface));
    for state in [KeyState::Pressed, KeyState::Released] {
        server.keyboard_input(38u32.into(), state, 3);
    }
    rd_method.commit(rd.events.ime_serial);
    rd.sync(&mut server)?;
    let end = server.flush_ime_keys(now).expect("new field still waiting");
    // This field never enables an IME. It gets only its own normal keys.
    assert!(server.flush_ime_keys(end).is_none());
    app.sync(&mut server)?;
    assert_eq!(app.events.keys, [(30, Pressed), (30, Released)]);

    // Once enabled, the buffered input belongs to this field only.
    fields[0].enable();
    fields[0].commit();
    app.sync(&mut server)?;
    server.keyboard_input(49u32.into(), KeyState::Pressed, 4);
    fields[0].disable();
    fields[0].commit();
    fields[0].enable();
    fields[0].commit();
    app.sync(&mut server)?;
    assert!(server.flush_ime_keys(now).is_none());
    assert_eq!(app.events.keys.len(), 2);
    Ok(())
}

#[test]
fn ime_grab_lasts_until_its_seat_is_returned() -> Result<()> {
    use axial_wl::RouteChange;
    let mut server = test_server("test")?;
    server.add_seat("reserved", &Default::default())?;
    let grab = |server: &mut WaylandControl, index| -> Result<Connection> {
        let (mut ime, method) = input_method(server, index)?;
        let _grab = method.grab_keyboard(&ime.queue.handle(), ());
        ime.sync(server)?;
        server.select_seat(index);
        assert!(server.any_keyboard_grab());
        Ok(ime.conn)
    };
    let _local = grab(&mut server, 0)?;
    let old = grab(&mut server, 1)?;
    server.release_routes(RouteChange::Viewport);
    assert!(server.any_keyboard_grab());
    server.release_routes(RouteChange::ReturnSeat);
    assert!(!server.any_keyboard_grab());
    server.select_seat(0);
    assert!(server.any_keyboard_grab());
    let _next = grab(&mut server, 1)?;
    old.display()
        .sync(&old.new_event_queue::<Client>().handle(), 0);
    assert!(old.flush().is_err());
    Ok(())
}

#[test]
fn commit_targets_only_the_enabled_field_on_the_selected_seat() -> Result<()> {
    check_field(false, false)?;
    check_field(true, false)?;
    check_field(true, true)
}

fn check_field(with_ime: bool, projected: bool) -> Result<()> {
    let mut server = test_server("test")?;
    server.add_seat("other", &Default::default())?;
    let mut ime = if with_ime {
        Some(input_method(&mut server, 1)?)
    } else {
        None
    };
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let manager: TextManager = peer.bind(1);
    let wire = if projected { 0 } else { 1 };
    let seat: wl_seat::WlSeat = peer.registry.bind(peer.events.seats[wire], 5, &qh, ());
    let _keyboard = seat.get_keyboard(&qh, ());
    let field = manager.get_text_input(&seat, &qh, ());
    let (_, surface) = peer.commit_surface(&mut server)?;
    server.select_seat(1);
    assert_eq!(server.claim_input(&surface, 0), Ok(projected.then_some(0)));
    server.focus(Some(surface.clone()));
    field.enable();
    peer.sync(&mut server)?;
    assert!(server.commit_text("uncommitted".into()).is_err());
    field.commit();
    peer.sync(&mut server)?;
    server.select_seat(0);
    if !projected {
        server.focus(Some(surface.clone()));
    }
    assert!(server.commit_text("wrong seat".into()).is_err());
    server.select_seat(1);
    if let Some((ime, method)) = &mut ime {
        ime.sync(&mut server)?;
        method.set_preedit_string("あ".into(), 3, 3);
        method.commit(ime.events.ime_serial);
        ime.sync(&mut server)?;
        assert!(server.commit_text("preedit".into()).is_err());
        method.commit_string("亜".into());
        ime.sync(&mut server)?;
        assert!(server.commit_text("pending".into()).is_err());
        method.commit(ime.events.ime_serial);
        ime.sync(&mut server)?;
        peer.sync(&mut server)?;
        assert_eq!(peer.events.text.remove(0).0.as_deref(), Some("亜"));
    }
    let message = "  日本語 A🙂\n  B ";
    server.commit_text(message.into())?;
    field.disable();
    field.commit();
    peer.sync(&mut server)?;
    assert_eq!(peer.events.text, [(Some(message.into()), 1)]);
    assert!(server.commit_text("disabled".into()).is_err());
    if let Some((mut ime, method)) = ime.filter(|_| projected) {
        // A single keyboard can change owners. Its previous IME must not
        // block or write to the new owner's field, even with edits in flight.
        field.enable();
        field.commit();
        peer.sync(&mut server)?;
        method.commit_string("previous field".into());
        method.commit(ime.events.ime_serial);
        method.commit_string("stale".into());
        ime.sync(&mut server)?;
        server.select_seat(0);
        assert_eq!(server.claim_input(&surface, 1), Ok(Some(1)));
        server.focus(Some(surface));
        field.enable();
        field.commit();
        peer.sync(&mut server)?;
        method.commit(ime.events.ime_serial);
        ime.sync(&mut server)?;
        server.commit_text("new owner".into())?;
        peer.sync(&mut server)?;
        assert_eq!(peer.events.text[1..], [(Some("new owner".into()), 4)]);
    }
    Ok(())
}
