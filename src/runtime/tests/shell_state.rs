use super::*;

use wayland_protocols_plasma::{
    idle::client::{
        org_kde_kwin_idle::OrgKdeKwinIdle,
        org_kde_kwin_idle_timeout::{self as timer, OrgKdeKwinIdleTimeout},
    },
    keystate::client::org_kde_kwin_keystate::{self as keys, OrgKdeKwinKeystate},
};
delegate_noop!(Client: ignore OrgKdeKwinIdle);
client_event!(OrgKdeKwinIdleTimeout, |s, _, e| {
    s.kde_idle.push(matches!(e, timer::Event::Idle));
});
client_event!(OrgKdeKwinKeystate, |s, _, e| {
    if let keys::Event::StateChanged { key, state } = e
        && key == keys::Key::Numlock as u32
    {
        s.num_lock.push(state == keys::State::Locked as u32);
    }
});

#[test]
fn only_primary_seat_drives_shell_lock_indicators() -> Result<()> {
    use smithay::backend::input::KeyState;

    let mut server = test_server("DP-5-Viewport")?;
    let mut peer = Peer::connect(&mut server, Some(axial_wl::ClientRole::Shell))?;
    let keys: OrgKdeKwinKeystate = peer.bind(4);
    keys.fetchStates();
    peer.conn.flush()?;
    server.dispatch()?;
    let other = server.add_seat("other", &Default::default())?;
    for seat in [other, 0] {
        server.select_seat(seat);
        server.keyboard_input(77u32.into(), KeyState::Pressed, 1);
        server.keyboard_input(77u32.into(), KeyState::Released, 2);
    }
    peer.receive(&mut server)?;
    assert_eq!(peer.events.num_lock, [false, true]);
    Ok(())
}

use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as idle, ExtIdleNotificationV1 as Notification},
    ext_idle_notifier_v1::ExtIdleNotifierV1 as Notifier,
};
delegate_noop!(Client: ignore Notifier);
impl Dispatch<Notification, bool> for Client {
    fn event(
        s: &mut Self,
        _: &Notification,
        e: idle::Event,
        input_only: &bool,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.idle_events
            .push((*input_only, matches!(e, idle::Event::Idled)));
    }
}

#[test]
fn idle_inhibition_does_not_mask_input_only_or_mix_seats() -> Result<()> {
    let mut server = test_server("DP-5-Viewport")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let seat: wl_seat::WlSeat = peer.bind(5);
    let manager: Notifier = peer.bind(2);
    let kde: OrgKdeKwinIdle = peer.bind(1);
    let timer = kde.get_idle_timeout(&seat, 100, &qh, ());
    let _regular = manager.get_idle_notification(100, &seat, &qh, false);
    let _input = manager.get_input_idle_notification(100, &seat, &qh, true);
    peer.conn.flush()?;
    server.dispatch()?;
    let later = Instant::now() + Duration::from_secs(1);
    assert_eq!(server.idle_deadline(later, true), None);
    let deadline = server
        .idle_deadline(later, false)
        .expect("later activity produces an idle deadline");
    assert_eq!(deadline, later + Duration::from_millis(100));
    server.idle_deadline(deadline, false);
    let other = server.add_seat("other", &Default::default())?;
    server.select_seat(other);
    server.input_activity();
    peer.receive(&mut server)?;
    assert_eq!(peer.events.idle_events, [(true, true), (false, true)]);
    assert_eq!(peer.events.kde_idle, [true]);
    timer.simulate_user_activity();
    peer.sync(&mut server)?;
    assert_eq!(peer.events.kde_idle, [true, false]);
    assert_eq!(peer.events.idle_events.len(), 2);
    server.select_seat(0);
    server.input_activity();
    server.input_activity();
    peer.receive(&mut server)?;
    assert_eq!(
        &peer.events.idle_events[2..],
        [(false, false), (true, false)]
    );
    Ok(())
}
