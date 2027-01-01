//! Each refresh or apply uses a short-lived connection, off the UI thread.
use super::{Change, Display, Session, Snapshot};
use std::collections::HashMap;
use std::{
    os::fd::AsFd,
    path::Path,
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output::Transform, wl_registry},
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1 as Settings,
    zwlr_output_configuration_v1::{self as config, ZwlrOutputConfigurationV1 as Config},
    zwlr_output_head_v1::{self as head, ZwlrOutputHeadV1 as Head},
    zwlr_output_manager_v1::{self as manager, ZwlrOutputManagerV1 as Manager},
    zwlr_output_mode_v1::{self as mode, ZwlrOutputModeV1 as Mode},
};

mod wire {
    use wayland_client::{self, backend as wayland_backend};
    use wayland_protocols_wlr::output_management::v1::client::{
        __interfaces::*, zwlr_output_configuration_v1,
    };
    wayland_scanner::generate_interfaces!("../axial-wl/axial-settings-v1.xml");
    wayland_scanner::generate_client_code!("../axial-wl/axial-settings-v1.xml");
}

use wire::axial_settings_v1::{AxialSettingsV1 as Editor, Event};
type Error = Box<dyn std::error::Error>;

pub(super) struct Confirmation {
    conn: Connection,
    editor: Editor,
    pub until: Instant,
    requested: bool,
}

impl Confirmation {
    pub fn keep(&mut self) {
        if !self.requested && Instant::now() < self.until {
            self.requested = true;
            self.editor.keep();
            self.flush();
        }
    }

    fn flush(&self) {
        if let Err(err) = self.conn.flush() {
            eprintln!("axial-ui: cannot send preview decision: {err}");
        }
    }
}

impl Drop for Confirmation {
    fn drop(&mut self) {
        if !self.requested {
            self.editor.revert();
            self.flush();
        }
    }
}

#[derive(Default)]
struct Info {
    name: String,
    position: [i64; 2],
    mode: Option<Mode>,
    rotation: Option<u32>,
    enabled: bool,
    scale: Option<f64>,
}

#[derive(Default)]
struct State {
    serial: Option<u32>,
    heads: Vec<(Head, Info)>,
    sizes: HashMap<Mode, [i32; 2]>,
    started: Option<Instant>,
    outcome: Option<Result<bool, String>>,
    recorded: Vec<u32>,
    session: Option<Session>,
}

impl State {
    fn snapshot(&self) -> Result<Snapshot, &'static str> {
        let mut displays = Vec::new();
        for (_, h) in &self.heads {
            if !h.enabled || h.scale != Some(1.) {
                return Err("Layout requires enabled displays at 100% scale.");
            }
            displays.push(Display {
                name: h.name.clone(),
                position: h.position,
                native: *h
                    .mode
                    .as_ref()
                    .and_then(|m| self.sizes.get(m))
                    .ok_or("Missing current display mode.")?,
                rotation: h
                    .rotation
                    .filter(|&r| r < 4)
                    .ok_or("Unsupported display transform.")?,
            });
        }
        if displays.is_empty() {
            return Err("No physical displays available.");
        }
        Ok(Snapshot {
            serial: self.serial.ok_or("Incomplete display list.")?,
            displays,
        })
    }
}

pub(in super::super) fn record(progress: impl Fn(Instant, Vec<u32>)) -> Result<Vec<u32>, Error> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let editor: Editor = globals
        .bind(&queue.handle(), 3..=3, ())
        .map_err(|_| "Restart Axial with key recording support to record a shortcut.")?;
    editor.record_shortcut();
    let mut state = State::default();
    while state.outcome.is_none() {
        queue.blocking_dispatch(&mut state)?;
        if state.outcome.is_none()
            && let Some(until) = state.started
        {
            progress(until, state.recorded.clone());
        }
    }
    state
        .outcome
        .expect("shortcut recording dispatch stops only after receiving a result")?;
    Ok(state.recorded)
}

pub(super) fn inspect(path: &Path) -> Result<Option<Session>, Error> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let editor: Editor = globals.bind(&queue.handle(), 1..=2, ())?;
    let resolved = path.canonicalize();
    editor.inspect(
        resolved
            .as_deref()
            .unwrap_or(path)
            .as_os_str()
            .as_encoded_bytes()
            .to_vec(),
    );
    let mut state = State::default();
    queue.roundtrip(&mut state)?;
    Ok(state.session)
}

pub(in super::super) fn read(conn: Connection) -> Result<Snapshot, Error> {
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let _: Manager = globals
        .bind(&queue.handle(), 1..=3, ())
        .map_err(|_| "This session does not offer Wayland display management.")?;
    let mut state = State::default();
    queue.roundtrip(&mut state)?;
    Ok(state.snapshot()?)
}

pub(super) fn apply(
    conn: Connection,
    change: Change,
    started: impl FnOnce(Confirmation),
) -> Result<bool, Error> {
    use nix::{
        fcntl::{FcntlArg, SealFlag, fcntl},
        sys::memfd::{MFdFlags, memfd_create},
    };
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let editor: Editor = globals
        .bind(&q, 1..=1, ())
        .map_err(|_| "Restart Axial with preview support before applying changes.")?;
    let mut state = State::default();
    match change {
        Change::Layout(previous, next) => {
            let manager: Manager = globals.bind(&q, 1..=3, ())?;
            queue.roundtrip(&mut state)?;
            if state.snapshot()? != previous {
                return Err("Displays changed. Refresh before applying.".into());
            }
            let config = manager.create_configuration(previous.serial, &q, ());
            for ((head, _), screen) in state.heads.iter().zip(next) {
                let props = config.enable_head(head, &q, ());
                let [x, y] = screen.position;
                props.set_position(x.try_into()?, y.try_into()?);
                props.set_transform(
                    Transform::try_from(screen.rotation)
                        .expect("layout rotations 0 through 3 are valid Wayland transforms"),
                );
            }
            editor.preview_layout(&config);
            config.apply();
        }
        Change::Scheduling(next) => {
            let file = std::fs::File::from(memfd_create(
                "axial-timing",
                MFdFlags::MFD_CLOEXEC | MFdFlags::MFD_ALLOW_SEALING,
            )?);
            serde_json::to_writer(&file, &next)?;
            fcntl(
                &file,
                FcntlArg::F_ADD_SEALS(
                    SealFlag::F_SEAL_WRITE | SealFlag::F_SEAL_GROW | SealFlag::F_SEAL_SHRINK,
                ),
            )?;
            editor.preview_schedule(file.as_fd());
        }
    }
    while state.started.is_none() && state.outcome.is_none() {
        queue.blocking_dispatch(&mut state)?;
    }
    if let Some(until) = state.started
        && state.outcome.is_none()
    {
        started(Confirmation {
            conn,
            editor,
            until,
            requested: false,
        });
    }
    while state.outcome.is_none() {
        queue.blocking_dispatch(&mut state)?;
    }
    Ok(state
        .outcome
        .expect("preview dispatch stops only after receiving a decision")?)
}

impl Dispatch<Editor, ()> for State {
    fn event(
        s: &mut Self,
        _: &Editor,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            Event::RecordingKey { code } => s.recorded.push(code),
            Event::Recorded { keys } => {
                let (codes, remainder) = keys.as_chunks::<4>();
                if remainder.is_empty() {
                    s.recorded = codes.iter().copied().map(u32::from_ne_bytes).collect();
                    s.outcome = Some(Ok(true));
                } else {
                    s.outcome = Some(Err("Invalid key sequence from Axial.".into()));
                }
            }
            Event::Current { capture } => {
                s.session = Some(Session {
                    capture: capture != 0,
                    connectors: Vec::new(),
                    virtual_seats: Vec::new(),
                })
            }
            Event::VirtualSeat { name } => {
                if let Some(session) = &mut s.session {
                    session.virtual_seats.push(name);
                }
            }
            Event::Connector { name } => {
                if let Some(session) = &mut s.session {
                    session.connectors.push(name);
                }
            }
            Event::Started { seconds } => {
                s.started = Some(Instant::now() + Duration::from_secs(seconds.into()))
            }
            Event::Kept => s.outcome = Some(Ok(true)),
            Event::Reverted => s.outcome = Some(Ok(false)),
            Event::Failed { message } => s.outcome = Some(Err(message)),
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<Manager, ()> for State {
    wayland_client::event_created_child!(State, Manager, [manager::EVT_HEAD_OPCODE => (Head, ())]);
    fn event(
        s: &mut Self,
        _: &Manager,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            manager::Event::Head { head } => s.heads.push((head, Info::default())),
            manager::Event::Done { serial } => s.serial = Some(serial),
            _ => {}
        }
    }
}

impl Dispatch<Head, ()> for State {
    wayland_client::event_created_child!(State, Head, [head::EVT_MODE_OPCODE => (Mode, ())]);
    fn event(
        s: &mut Self,
        head: &Head,
        event: head::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, h)) = s.heads.iter_mut().find(|(id, _)| id == head) else {
            return;
        };
        match event {
            head::Event::Name { name } => h.name = name,
            head::Event::Position { x, y } => h.position = [x.into(), y.into()],
            head::Event::CurrentMode { mode } => h.mode = Some(mode),
            head::Event::Transform {
                transform: WEnum::Value(t),
            } => h.rotation = Some(t as u32),
            head::Event::Enabled { enabled } => h.enabled = enabled != 0,
            head::Event::Scale { scale } => h.scale = Some(scale),
            head::Event::Finished => s.heads.retain(|(id, _)| id != head),
            _ => {}
        }
    }
}

impl Dispatch<Mode, ()> for State {
    fn event(
        s: &mut Self,
        mode: &Mode,
        event: mode::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            mode::Event::Size { width, height } => {
                s.sizes.insert(mode.clone(), [width, height]);
            }
            mode::Event::Finished => {
                s.sizes.remove(mode);
            }
            _ => {}
        }
    }
}

impl Dispatch<Config, ()> for State {
    fn event(
        s: &mut Self,
        _: &Config,
        event: config::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            config::Event::Succeeded => (),
            config::Event::Cancelled => {
                s.outcome = Some(Err("Displays changed. Refresh before applying.".into()))
            }
            _ => s.outcome = Some(Err("The compositor rejected the display layout.".into())),
        }
    }
}

delegate_noop!(State: ignore Settings);
