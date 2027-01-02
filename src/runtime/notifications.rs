//! All desktop notifications use one ordered worker. The notification daemon can
//! itself be a Wayland client, so the event loop must never wait for its reply.
use std::{
    sync::{
        Arc, OnceLock, Weak,
        mpsc::{SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};

use dbus::{
    arg::{PropMap, Variant},
    blocking::Connection,
};

use super::{Reload, Result};

#[derive(Default)]
pub(super) struct Notifications(Option<SyncSender<Message>>);

enum Message {
    Show(&'static str, String, Option<Weak<Warning>>),
    Dismiss(u32),
}

/// The operation owns its warning. Dropping the last reference cancels a
/// queued warning or closes one already accepted by the desktop.
pub(crate) struct Warning {
    sender: SyncSender<Message>,
    duration: Duration,
    shown: OnceLock<(u32, Instant)>,
}

impl Warning {
    pub fn deadline(&self) -> Option<Instant> {
        self.shown.get().map(|(_, at)| *at + self.duration)
    }
}

impl Drop for Warning {
    fn drop(&mut self) {
        if let Some(&(id, _)) = self.shown.get()
            && let Err(e) = self.sender.try_send(Message::Dismiss(id))
        {
            eprintln!("axial: dismissing notification: {e}");
        }
    }
}

impl Notifications {
    pub fn report(&mut self, result: Result<Reload>) {
        let (title, body) = match result {
            Err(error) => ("Settings reload failed", error.to_string()),
            Ok(update) => {
                let mut changes = if update.changed.is_empty() {
                    "No live settings changed".to_string()
                } else {
                    format!("Applied: {}", update.changed.join(", "))
                };
                if !update.restart.is_empty() {
                    changes.push_str(&format!(
                        ". Restart required: {}",
                        update.restart.join(", ")
                    ));
                }
                match update.warning {
                    Some(reason) => ("Settings reload warning", format!("{changes}. {reason}")),
                    None => ("Settings reloaded", changes),
                }
            }
        };
        self.show(title, body);
    }

    pub fn show(&mut self, title: &'static str, body: String) {
        self.send(title, body, None);
    }

    pub fn warn(&mut self, title: &'static str, body: String, duration: Duration) -> Arc<Warning> {
        let warning = Arc::new(Warning {
            sender: self.sender().clone(),
            duration,
            shown: OnceLock::new(),
        });
        self.send(title, body, Some(Arc::downgrade(&warning)));
        warning
    }

    fn send(&mut self, title: &'static str, body: String, warning: Option<Weak<Warning>>) {
        log::warn!(target: "axial.report", "{title}");
        eprintln!("axial: {title}: {body}");
        // YAML diagnostics can include lines of the user's configuration.
        let body = body
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(320)
            .collect();
        if let Err(e) = self.sender().try_send(Message::Show(title, body, warning)) {
            eprintln!("axial: cannot queue desktop notification: {e}");
        }
    }

    fn sender(&mut self) -> &SyncSender<Message> {
        self.0.get_or_insert_with(|| {
            let (tx, rx) = sync_channel(8);
            std::thread::spawn(move || {
                let mut bus = None;
                for message in rx {
                    if let Err(e) = deliver(&mut bus, message) {
                        eprintln!("axial: desktop notification unavailable: {e}");
                    }
                }
            });
            tx
        })
    }
}

fn deliver(bus: &mut Option<Connection>, message: Message) -> dbus::Result<()> {
    const SERVICE: &str = "org.freedesktop.Notifications";
    if bus.is_none() {
        *bus = Some(Connection::new_session()?);
    }
    let proxy = bus
        .as_ref()
        .expect("Sending a desktop notification requires the session bus just opened")
        .with_proxy(
            SERVICE,
            "/org/freedesktop/Notifications",
            Duration::from_secs(2),
        );
    let (title, body, warning) = match message {
        Message::Dismiss(id) => return proxy.method_call(SERVICE, "CloseNotification", (id,)),
        Message::Show(title, body, Some(weak)) => {
            let Some(warning) = weak.upgrade() else {
                return Ok(());
            };
            (title, body, Some(warning))
        }
        Message::Show(title, body, None) => (title, body, None),
    };
    let mut hints = PropMap::new();
    let timeout = if let Some(warning) = &warning {
        const CRITICAL: u8 = 2;
        hints.insert("urgency".into(), Variant(Box::new(CRITICAL)));
        warning.duration.as_millis() as i32
    } else {
        -1
    };
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let (id,): (u32,) = proxy.method_call(
        SERVICE,
        "Notify",
        (
            "Axial",
            0u32,
            "",
            title,
            body,
            Vec::<&str>::new(),
            hints,
            timeout,
        ),
    )?;
    if let Some(warning) = warning {
        let _ = warning.shown.set((id, Instant::now()));
    }
    Ok(())
}
