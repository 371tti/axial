//! The compositor owns the timeout. Dropping the dialog also cancels a pending trial.
use super::*;
use anti_webui_md3e::components::dialog;
use axial_config::Scheduling;
use wayland_client::Connection;

mod protocol;
pub(super) use protocol::{read, record};

#[derive(Clone)]
pub(super) struct Session {
    pub capture: bool,
    pub connectors: Vec<String>,
    pub virtual_seats: Vec<String>,
}

pub(super) fn inspect(live: Draft) -> Signal<Option<Result<Option<Session>, String>>> {
    let scope = signal(None);
    let ready = ui_channel(move |result| scope.set(Some(result)));
    let path = live.path.get_untracked();
    std::thread::spawn(move || {
        ready.send(match path {
            Some(path) => protocol::inspect(&path).map_err(|e| e.to_string()),
            None => Ok(None),
        });
    });
    scope
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Display {
    pub name: String,
    pub position: [i64; 2],
    pub native: [i32; 2],
    pub rotation: u32,
}

#[derive(Clone, PartialEq)]
pub(super) struct Snapshot {
    pub serial: u32,
    pub displays: Vec<Display>,
}

pub(super) enum Change {
    Layout(Snapshot, Vec<Display>),
    Scheduling(Scheduling),
}

enum Event {
    Started(protocol::Confirmation),
    Finished(Result<bool, String>),
}

#[derive(Clone, Copy)]
pub(super) struct Preview {
    pub busy: Signal<bool>,
    active: Signal<Option<protocol::Confirmation>>,
    events: Signal<UiSender<Event>>,
}

impl Preview {
    pub fn new(finish: impl Fn(Result<bool, String>) + 'static) -> Self {
        let busy = signal(false);
        let active = signal(None);
        let events = ui_channel(move |event| match event {
            Event::Started(confirmation) => active.set(Some(confirmation)),
            Event::Finished(result) => {
                // Keep the connection until the confirmed file has been replaced.
                let _guard = active.update(Option::take);
                busy.set(false);
                finish(result);
            }
        });
        Self {
            busy,
            active,
            events: signal(events),
        }
    }

    pub fn apply(self, change: Change) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        let events = self.events.get_untracked();
        std::thread::spawn(move || {
            let result = Connection::connect_to_env()
                .map_err(|e| e.to_string())
                .and_then(|conn| {
                    protocol::apply(conn, change, |c| events.send(Event::Started(c)))
                        .map_err(|e| e.to_string())
                });
            events.send(Event::Finished(result));
        });
    }

    pub fn dialog(self, title: &'static str, height: Signal<f32>) -> impl IntoView {
        let revert = move || self.active.set(None);
        dialog(
            move || self.active.with(Option::is_some),
            revert,
            move || {
                let seconds = signal(0);
                let tick = signal(());
                effect(move || {
                    if let Some(until) = self.active.with(|c| c.as_ref().map(|c| c.until)) {
                        tick.get();
                        let remaining = until.saturating_duration_since(Instant::now());
                        let n = remaining.as_millis().div_ceil(1000) as u64;
                        seconds.set_if_changed(n);
                        if n > 0 {
                            set_timeout(remaining - Duration::from_secs(n - 1), move || {
                                tick.set(())
                            });
                        }
                    }
                });
                dialog_body(height)
                    .child(div().text_size(22_f32).child(title))
                    .child(text(move || {
                        format!(
                            "Restoring the previous settings in {} seconds.",
                            seconds.get()
                        )
                    }))
                    .child(
                        row()
                            .justify_end()
                            .gap(12_f32)
                            .child(text_button("Revert").on_click(move |_| revert()))
                            .child(
                                styled_button(
                                    "Keep changes",
                                    ButtonStyle::filled().disabled_when(move || seconds.get() == 0),
                                )
                                .on_click(move |_| {
                                    self.active.update(|active| {
                                        if let Some(c) = active {
                                            c.keep();
                                        }
                                    });
                                }),
                            ),
                    )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_wl::{ClientRole, OutputMode, WaylandControl, WlEvent};
    use std::{os::unix::net::UnixStream, sync::mpsc, thread};
    use wayland_server::ListeningSocket;

    #[test]
    fn previews_restore_on_timeout_or_failure_and_exclude_competing_edits()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let socket = dir.path().join("wayland");
        let listener = ListeningSocket::bind_absolute(socket.clone())?;
        let file = dir.path().join("outputs.json");
        let mode = OutputMode::new(3840, 2160, 60000);
        let mut server =
            WaylandControl::new("A", mode, &Default::default(), Default::default(), "seat0")?;
        server.enable_settings(dir.path().join("config.yaml"), vec![], false);
        server.enable_output_management(file.clone(), Default::default());
        server.add_output("B", mode)?;
        enum Interrupt {
            Expire,
            Reconnect,
        }
        let (interrupt, interruptions) = mpsc::channel();
        let (reloaded, reload) = mpsc::channel();
        let timing = Scheduling {
            mode: axial_config::ClientScheduling::Hybrid,
            margin_us: 187.try_into()?,
            ..Default::default()
        };
        let expected = timing.clone();
        let client = thread::spawn(move || {
            let connect = || {
                Connection::from_socket(UnixStream::connect(&socket).expect("private socket"))
                    .expect("client")
            };
            let read = || read(connect()).expect("query");
            let original = read();
            let rotated = |base| {
                let mut next = original.displays.clone();
                next[1].rotation = 1;
                next[1].position = [-2160, 0];
                Change::Layout(base, next)
            };
            for reason in [Interrupt::Expire, Interrupt::Reconnect] {
                let mut pending = None;
                assert!(
                    !protocol::apply(connect(), rotated(read()), |c| {
                        assert_eq!(read().displays[1].rotation, 1);
                        assert!(!file.exists());
                        pending = Some(c);
                        interrupt.send(reason).expect("interrupt preview");
                    })
                    .expect("interrupted")
                );
                pending.take().expect("trial started").keep();
                assert_eq!(read().displays, original.displays);
                assert!(!file.exists());
            }
            assert!(!protocol::apply(connect(), rotated(read()), drop).expect("dismiss"));
            assert_eq!(read().displays, original.displays);
            assert!(!file.exists());
            // A failed atomic rename must also undo the live rotation.
            std::fs::create_dir(&file).expect("block the state file");
            assert!(protocol::apply(connect(), rotated(read()), |mut c| c.keep()).is_err());
            assert_eq!(read().displays, original.displays);
            std::fs::remove_dir(&file).expect("unblock the state file");
            assert!(protocol::apply(connect(), rotated(read()), |mut c| c.keep()).expect("keep"));
            assert!(file.exists());
            let saved = read();
            assert_eq!(saved.displays[1].position, [-2160, 0]);
            assert_eq!(saved.displays[1].rotation, 1);
            assert!(
                protocol::apply(
                    connect(),
                    Change::Layout(original.clone(), original.displays),
                    drop
                )
                .is_err()
            );
            assert_eq!(read().displays, saved.displays);

            // A confirmed schedule must stay active during the editor's atomic save.
            let schedule = || Change::Scheduling(timing.clone());
            let mut saving = None;
            assert!(
                protocol::apply(connect(), schedule(), |mut c| {
                    c.keep();
                    saving = Some(c);
                })
                .expect("confirm schedule")
            );
            assert!(protocol::apply(connect(), schedule(), drop).is_err());
            drop(saving);
            reload
                .recv_timeout(Duration::from_secs(2))
                .expect("reload after saving");
            assert!(!protocol::apply(connect(), schedule(), drop).expect("dismiss schedule"));
        });
        let start = Instant::now();
        while !client.is_finished() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "display management stalled"
            );
            server.accept(&listener, |_| Some(ClientRole::Settings))?;
            server.dispatch()?;
            while let Some(event) = server.next_event() {
                if matches!(event, WlEvent::ReloadSettings) {
                    assert!(server.testing_schedule());
                    server.cancel_schedule_preview();
                    reloaded.send(())?;
                }
            }
            if let Some(next) = server.start_schedule_preview::<Scheduling>() {
                assert_eq!(next, expected);
            }
            if let Ok(reason) = interruptions.try_recv() {
                match reason {
                    Interrupt::Expire => {
                        server.expire_preview(server.preview_deadline().expect("preview active"))
                    }
                    Interrupt::Reconnect => {
                        server.disconnect_output(1);
                        server.reconnect_output(1, mode)?;
                    }
                }
            }
            server.flush()?;
            thread::sleep(Duration::from_millis(1));
        }
        client.join().expect("client result");
        assert!(!server.testing_schedule());
        Ok(())
    }
}
