//! A small Wayland client for events that cannot be inferred from a screenshot.
mod cursor;
mod damage;
mod sync;
use std::{
    collections::HashMap,
    io::{self, Write},
    os::fd::AsFd,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_registry::WlRegistry,
        wl_seat,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    wp::text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3 as TextManager, zwp_text_input_v3 as text,
    },
    xdg::{
        foreign::zv2::client::{
            zxdg_exported_v2::ZxdgExportedV2,
            zxdg_exporter_v2::{self, ZxdgExporterV2},
        },
        shell::client::{xdg_surface, xdg_toplevel::XdgToplevel, xdg_wm_base},
    },
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const W: i32 = 256;
const H: i32 = 128;

#[derive(Default)]
struct Client {
    configured: bool,
    busy: Vec<bool>,
    callbacks: usize,
    node: Option<u64>,
    seats: HashMap<u32, String>,
    cursor: cursor::State,
}

impl Dispatch<WlRegistry, GlobalListContents> for Client {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Client: ignore WlCompositor);
delegate_noop!(Client: ignore WlSurface);
delegate_noop!(Client: ignore WlShm);
delegate_noop!(Client: ignore WlShmPool);
delegate_noop!(Client: ignore WlBuffer);
delegate_noop!(Client: ignore XdgToplevel);
delegate_noop!(Client: ignore TextManager);
delegate_noop!(Client: ignore ZxdgExporterV2);
delegate_noop!(Client: ignore ZxdgExportedV2);

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Client {
    fn event(
        _: &mut Self,
        wm: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial)
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for Client {
    fn event(
        state: &mut Self,
        surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            state.configured = true;
        }
    }
}
impl Dispatch<wl_seat::WlSeat, u32> for Client {
    fn event(
        state: &mut Self,
        _: &wl_seat::WlSeat,
        event: wl_seat::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Name { name } = event {
            state.seats.insert(*id, name);
        }
    }
}
impl Dispatch<text::ZwpTextInputV3, u32> for Client {
    fn event(
        state: &mut Self,
        field: &text::ZwpTextInputV3,
        event: text::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            text::Event::Enter { .. } => {
                field.enable();
                field.commit();
                println!("enabled {}", state.seats[id]);
            }
            text::Event::CommitString { text } => {
                println!("{}", serde_json::json!([state.seats[id], text]))
            }
            _ => {}
        }
    }
}

fn checkpoint(message: &str) -> Result<()> {
    println!("{message}");
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err("runner disconnected".into());
    }
    Ok(())
}

fn rejected(
    conn: &Connection,
    object: &impl wayland_client::Proxy,
    code: impl Into<u32>,
) -> Result<()> {
    let id = object.id().protocol_id();
    conn.roundtrip()
        .expect_err("invalid Wayland request was accepted");
    let error = conn
        .protocol_error()
        .ok_or("disconnected without a protocol error")?;
    assert_eq!((error.object_id, error.code), (id, code.into()));
    Ok(())
}

fn main() -> Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Client>(&conn)?;
    let qh = queue.handle();
    let mut client = Client::default();
    let mode = std::env::args().nth(1).ok_or("expected a scenario")?;
    if mode == "cursor" {
        return cursor::exercise(&globals, queue, &mut client);
    }
    let version = match mode.as_str() {
        "sync" | "disconnect" => 7,
        _ => 4,
    };
    let comp: WlCompositor = globals.bind(&qh, version..=version, ())?;
    let wm: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=1, ())?;
    let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
    let surface = comp.create_surface(&qh, ());
    if mode == "invalid-export" {
        let exporter: ZxdgExporterV2 = globals.bind(&qh, 1..=1, ())?;
        exporter.export_toplevel(&surface, &qh, ());
        return rejected(&conn, &exporter, zxdg_exporter_v2::Error::InvalidSurface);
    }
    let shell = wm.get_xdg_surface(&surface, &qh, ());
    let top = shell.get_toplevel(&qh, ());
    top.set_title("Wayland check".into());
    if mode == "unconfigured" {
        let file = tempfile::tempfile()?;
        file.set_len(4)?;
        let pool = shm.create_pool(file.as_fd(), 4, &qh, ());
        let pixel = pool.create_buffer(0, 1, 1, 4, Format::Xrgb8888, &qh, ());
        surface.attach(Some(&pixel), 0, 0);
        surface.commit();
        return rejected(&conn, &shell, xdg_surface::Error::UnconfiguredBuffer);
    }
    if mode == "text" {
        let manager: TextManager = globals.bind(&qh, 1..=1, ())?;
        for g in globals
            .contents()
            .clone_list()
            .iter()
            .filter(|g| g.interface == "wl_seat")
        {
            let seat: wl_seat::WlSeat = globals.registry().bind(g.name, 5, &qh, g.name);
            manager.get_text_input(&seat, &qh, g.name);
        }
    }
    surface.commit();
    while !client.configured {
        queue.blocking_dispatch(&mut client)?;
    }
    if mode == "bench" {
        let regions = serde_json::from_str(&std::env::args().nth(2).ok_or("expected rectangles")?)?;
        return damage::bench(&mut client, &mut queue, &surface, &shm, regions);
    }
    let mut file = tempfile::tempfile()?;
    file.write_all(&[0, 0, 255, 255].repeat((W * H) as usize))?;
    let pool = shm.create_pool(file.as_fd(), W * H * 4, &qh, ());
    let red = pool.create_buffer(0, W, H, W * 4, Format::Xrgb8888, &qh, ());
    surface.attach(Some(&red), 0, 0);
    surface.damage_buffer(0, 0, W, H);
    surface.commit();
    queue.roundtrip(&mut client)?;
    match mode.as_str() {
        "damage" => damage::exercise(&mut client, &mut queue, &surface, &shm),
        "text" => loop {
            queue.blocking_dispatch(&mut client)?;
        },
        "sync" | "disconnect" => {
            drop(conn);
            let destroy = (mode == "sync").then_some((shell, top));
            sync::exercise(&globals, queue, &mut client, &surface, destroy)
        }
        _ => Err("unknown scenario".into()),
    }
}
