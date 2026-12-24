//! Each refresh or apply uses a short-lived connection, off the UI thread.
use super::Display;
use std::collections::HashMap;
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

#[derive(Clone, PartialEq)]
pub(super) struct Snapshot {
    pub serial: u32,
    pub displays: Vec<Display>,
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
    result: Option<Result<(), &'static str>>,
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

pub(super) fn request(
    conn: Connection,
    change: Option<(Snapshot, Vec<Display>)>,
) -> Result<Snapshot, Box<dyn std::error::Error>> {
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let manager: Manager = globals
        .bind(&q, 1..=3, ())
        .map_err(|_| "This session does not offer Wayland display management.")?;
    let mut state = State::default();
    queue.roundtrip(&mut state)?;
    let current = state.snapshot()?;
    let Some((previous, next)) = change else {
        return Ok(current);
    };
    if current != previous {
        return Err("Displays changed. Refresh before applying.".into());
    }
    let config = manager.create_configuration(current.serial, &q, ());
    for ((head, _), screen) in state.heads.iter().zip(next) {
        let props = config.enable_head(head, &q, ());
        let [x, y] = screen.position;
        props.set_position(x.try_into()?, y.try_into()?);
        props.set_transform(Transform::try_from(screen.rotation).expect("quarter turns"));
    }
    config.apply();
    while state.result.is_none() {
        queue.blocking_dispatch(&mut state)?;
    }
    config.destroy();
    state.result.take().expect("configuration completed")?;
    queue.roundtrip(&mut state)?;
    Ok(state.snapshot()?)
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
        s.result = Some(match event {
            config::Event::Succeeded => Ok(()),
            config::Event::Cancelled => Err("Displays changed. Refresh before applying."),
            _ => Err("The compositor rejected the display layout."),
        });
    }
}

delegate_noop!(State: ignore Settings);
