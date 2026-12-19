use std::{
    sync::mpsc::{SyncSender, sync_channel},
    time::Duration,
};

use dbus::{arg::PropMap, blocking::Connection};

use super::{Reload, Result};

#[derive(Default)]
pub(super) struct Notifications(Option<SyncSender<(&'static str, String)>>);

impl Notifications {
    pub fn report(&mut self, result: Result<Reload>) {
        let (title, body) = match result {
            Err(error) => ("Settings reload failed", error.to_string()),
            Ok(update) => {
                let changes = if update.changed.is_empty() {
                    "No live settings changed".to_string()
                } else {
                    format!("Applied: {}", update.changed.join(", "))
                };
                match update.warning {
                    Some(reason) => ("Settings reload warning", format!("{changes}. {reason}")),
                    None => ("Settings reloaded", changes),
                }
            }
        };
        eprintln!("axial: {title}: {body}");

        // YAML diagnostics can include lines of the user's configuration.
        let body = body
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(320)
            .collect();

        // A notification daemon can be a client of this compositor.
        // Never wait for its D-Bus response on the Wayland event loop.
        let tx = self.0.get_or_insert_with(|| {
            let (tx, rx) = sync_channel::<(&str, String)>(8);
            std::thread::spawn(move || {
                for (title, body) in rx {
                    if let Err(e) = notify(title, &body) {
                        eprintln!("axial: desktop notification unavailable: {e}");
                    }
                }
            });
            tx
        });
        if let Err(e) = tx.try_send((title, body)) {
            eprintln!("axial: cannot queue desktop notification: {e}");
        }
    }
}

fn notify(title: &str, body: &str) -> dbus::Result<()> {
    const SERVICE: &str = "org.freedesktop.Notifications";
    let bus = Connection::new_session()?;
    let proxy = bus.with_proxy(
        SERVICE,
        "/org/freedesktop/Notifications",
        Duration::from_secs(2),
    );
    // Notification bodies support markup. Keep parser diagnostics literal.
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let _: (u32,) = proxy.method_call(
        SERVICE,
        "Notify",
        (
            "Axial",
            0u32,
            "",
            title,
            body,
            Vec::<&str>::new(),
            PropMap::new(),
            -1i32,
        ),
    )?;
    Ok(())
}
