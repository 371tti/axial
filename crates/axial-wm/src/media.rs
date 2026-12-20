use std::{
    sync::mpsc::{SyncSender, sync_channel},
    time::Duration,
};

use dbus::blocking::{Connection, stdintf::org_freedesktop_dbus::Properties};
use serde::Deserialize;

#[derive(serde::Serialize, Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    VolumeUp,
    VolumeDown,
    Mute,
    MicMute,
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
    Stop,
}

#[derive(Default)]
pub(super) struct MediaControls(Option<SyncSender<Media>>);

impl MediaControls {
    pub fn send(&mut self, key: Media) {
        let tx = self.0.get_or_insert_with(|| {
            // Serialize relative volume changes and keep D-Bus off the event loop.
            let (tx, rx) = sync_channel::<Media>(64);
            std::thread::spawn(move || {
                let mut pending = None;
                while let Some(key) = pending.take().or_else(|| rx.recv().ok()) {
                    let mut steps = 1;
                    if matches!(key, Media::VolumeUp | Media::VolumeDown) {
                        while steps < 20 {
                            match rx.try_recv() {
                                Ok(next) if next == key => steps += 1,
                                other => {
                                    pending = other.ok();
                                    break;
                                }
                            }
                        }
                    }
                    if let Err(error) = key.run(steps) {
                        eprintln!("axial: {key:?}: {error}");
                    }
                }
            });
            tx
        });
        if let Err(error) = tx.try_send(key) {
            eprintln!("axial: {key:?}: {error}");
        }
    }
}

impl Media {
    fn run(self, steps: u32) -> Result<(), Box<dyn std::error::Error>> {
        use Media::*;
        let mut cmd = std::process::Command::new("wpctl");
        let sink = "@DEFAULT_AUDIO_SINK@";
        match self {
            VolumeUp => cmd.args(["set-volume", "-l", "1.0", sink, &format!("{}%+", steps * 5)]),
            VolumeDown => cmd.args(["set-volume", sink, &format!("{}%-", steps * 5)]),
            Mute => cmd.args(["set-mute", sink, "toggle"]),
            MicMute => cmd.args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]),
            PlayPause => return playback("PlayPause"),
            Play => return playback("Play"),
            Pause => return playback("Pause"),
            Next => return playback("Next"),
            Previous => return playback("Previous"),
            Stop => return playback("Stop"),
        };
        let status = cmd.status()?;
        if !status.success() {
            return Err(format!("wpctl exited with {status}").into());
        }
        Ok(())
    }
}

fn playback(method: &str) -> Result<(), Box<dyn std::error::Error>> {
    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
    const TIMEOUT: Duration = Duration::from_millis(500);
    let bus = Connection::new_session()?;
    let daemon = bus.with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", TIMEOUT);
    let (names,): (Vec<String>,) = daemon.method_call("org.freedesktop.DBus", "ListNames", ())?;
    let mut selected = None;
    let mut priority = 0;
    for name in names
        .iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
    {
        let player = bus.with_proxy(name.as_str(), "/org/mpris/MediaPlayer2", TIMEOUT);
        let status: String = match player.get(PLAYER, "PlaybackStatus") {
            Ok(status) => status,
            Err(error) => {
                eprintln!("axial: {name}: {error}");
                continue;
            }
        };
        let rank = match status.as_str() {
            "Playing" => 3,
            "Paused" => 2,
            _ => 1,
        };
        if rank > priority {
            selected = Some(player);
            priority = rank;
        }
        if rank == 3 {
            break;
        }
    }
    Ok(selected
        .ok_or("no MPRIS player on this session bus")?
        .method_call(PLAYER, method, ())?)
}
