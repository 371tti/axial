use axial_management::{Plan, Reply, State};
use axial_wmc::{Candidate, complete, execute, parse, plan};
use smithay_client_toolkit::reexports::{
    calloop::{EventLoop, channel},
    calloop_wayland_source::WaylandSource,
};
use std::{io, num::NonZeroU32, thread};
mod draw;

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_seat, wl_surface},
};

const WIDTH: u32 = 1120;
const HEIGHT: u32 = 680;

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "call".into());
    if mode != "move" && mode != "call" {
        return Err("usage: axial-wmc-ui [move|call]".into());
    }
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shell = LayerShell::bind(&globals, &qh).map_err(|_| "zwlr_layer_shell_v1 unavailable")?;
    let shm = Shm::bind(&globals, &qh)?;
    let pool = SlotPool::new((WIDTH * HEIGHT * 4) as usize, &shm)?;
    let mut app = App {
        registry: RegistryState::new(&globals),
        seat: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        shm,
        layer: None,
        pool,
        width: WIDTH,
        height: HEIGHT,
        keyboard: None,
        keyboard_seat: None,
        configured: false,
        closed: false,
        mode,
        input: String::new(),
        cursor: 0,
        state: None,
        plan: None,
        diagnostic: None,
        candidates: Vec::new(),
        selected: 0,
        dirty: true,
        pending: false,
        ipc_error: None,
    };
    queue.roundtrip(&mut app)?;
    let requested_output = std::env::args().nth(2);
    let output = requested_output
        .as_deref()
        .map(|name| {
            app.outputs
                .outputs()
                .find(|out| {
                    app.outputs.info(out).and_then(|info| info.name).as_deref() == Some(name)
                })
                .ok_or_else(|| format!("Wayland output {name:?} is unavailable"))
        })
        .transpose()?;
    let surface = compositor.create_surface(&qh);
    let layer = shell.create_layer_surface(
        &qh,
        surface,
        Layer::Overlay,
        Some("axial-wmc"),
        output.as_ref(),
    );
    // With no anchors the compositor centers this fixed-size overlay.
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    let (w, h) = output
        .as_ref()
        .and_then(|o| app.outputs.info(o))
        .and_then(|o| o.logical_size)
        .map_or((WIDTH, HEIGHT), |(w, h)| {
            (WIDTH.min(w as u32), HEIGHT.min(h as u32))
        });
    layer.set_size(w, h);
    layer.commit();
    app.layer = Some(layer);
    let mut events = EventLoop::<App>::try_new()?;
    WaylandSource::new(conn, queue).insert(events.handle())?;
    let (tx, rx) = channel::channel();
    events.handle().insert_source(rx, |event, _, app| {
        match event {
            channel::Event::Msg(Reply::State(state)) => app.state = Some(state),
            channel::Event::Msg(Reply::Rejected(reason)) => {
                app.pending = false;
                app.ipc_error = Some(reason);
            }
            channel::Event::Msg(Reply::Applied) | channel::Event::Closed => app.closed = true,
        }
        app.dirty = true;
    })?;
    thread::spawn(move || {
        for result in serde_json::Deserializer::from_reader(io::stdin().lock()).into_iter::<Reply>()
        {
            match result {
                Ok(reply) => {
                    if tx.send(reply).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("axial-wmc-ui: {error}");
                    break;
                }
            }
        }
    });
    while !app.closed {
        events.dispatch(None, &mut app)?;
        if app.dirty && app.configured && !app.closed {
            app.rebuild();
            app.draw()?;
            app.dirty = false;
        }
    }
    Ok(())
}

struct App {
    registry: RegistryState,
    seat: SeatState,
    outputs: OutputState,
    shm: Shm,
    layer: Option<LayerSurface>,
    pool: SlotPool,
    width: u32,
    height: u32,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    keyboard_seat: Option<wl_seat::WlSeat>,
    configured: bool,
    closed: bool,
    mode: String,
    input: String,
    cursor: usize,
    state: Option<State>,
    plan: Option<Plan>,
    diagnostic: Option<String>,
    candidates: Vec<Candidate>,
    selected: usize,
    dirty: bool,
    pending: bool,
    ipc_error: Option<String>,
}

impl App {
    fn rebuild(&mut self) {
        let Some(state) = &self.state else {
            self.diagnostic = Some("Waiting for window state…".into());
            return;
        };
        self.candidates = complete(&self.input, self.cursor, &state.windows);
        self.selected = self.selected.min(self.candidates.len().saturating_sub(1));
        self.diagnostic = self.ipc_error.clone();
        self.plan = parse(&format!("{} {}", self.mode, self.input))
            .and_then(|cmd| plan(&cmd, state))
            .map_err(|e| {
                if !self.input.trim().is_empty() {
                    self.diagnostic = Some(e)
                }
            })
            .ok();
    }

    fn key(&mut self, event: KeyEvent) {
        if self.pending {
            return;
        }
        let prev = self.input[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.cursor
            + self.input[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        let edit = match event.keysym {
            Keysym::Escape => {
                self.closed = true;
                return;
            }
            Keysym::Return | Keysym::KP_Enter => {
                if !self.dirty
                    && let Some(plan) = &self.plan
                {
                    match execute(plan, io::stdout().lock()) {
                        Ok(()) => self.pending = true,
                        Err(error) => {
                            self.ipc_error = Some(error.to_string());
                            self.dirty = true;
                        }
                    }
                }
                return;
            }
            Keysym::Tab => {
                if self.dirty {
                    self.rebuild()
                }
                let Some(c) = self.candidates.get(self.selected) else {
                    return;
                };
                Some((c.range.clone(), c.reference.as_str()))
            }
            Keysym::Up => {
                self.selected = self.selected.saturating_sub(1);
                None
            }
            Keysym::Down => {
                self.selected = (self.selected + 1).min(self.candidates.len().saturating_sub(1));
                None
            }
            Keysym::Left => {
                self.cursor = prev;
                None
            }
            Keysym::Right => {
                self.cursor = next;
                None
            }
            Keysym::Home => {
                self.cursor = 0;
                None
            }
            Keysym::End => {
                self.cursor = self.input.len();
                None
            }
            Keysym::BackSpace => Some((prev..self.cursor, "")),
            Keysym::Delete => Some((self.cursor..next, "")),
            _ => {
                let Some(s) = event
                    .utf8
                    .as_deref()
                    .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                else {
                    return;
                };
                Some((self.cursor..self.cursor, s))
            }
        };
        if let Some((range, s)) = edit {
            self.cursor = range.start + s.len();
            self.input.replace_range(range, s);
            self.ipc_error = None;
            self.selected = 0;
        }
        self.dirty = true;
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}
impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}
impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }
    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &LayerSurface,
        c: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.width = NonZeroU32::new(c.new_size.0).map_or(WIDTH, NonZeroU32::get);
        self.height = NonZeroU32::new(c.new_size.1).map_or(HEIGHT, NonZeroU32::get);
        self.configured = true;
        self.dirty = true;
        let _ = qh;
    }
}
impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Keyboard
            && self.keyboard.is_none()
            && self.seat.info(&seat).and_then(|info| info.name).as_deref() == Some("seat0")
        {
            self.keyboard = self.seat.get_keyboard(qh, &seat, None).ok();
            if self.keyboard.is_some() {
                self.keyboard_seat = Some(seat);
            }
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Keyboard && self.keyboard_seat.as_ref() == Some(&seat) {
            self.keyboard.take();
            self.keyboard_seat.take();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}
impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        if self
            .layer
            .as_ref()
            .is_some_and(|layer| layer.wl_surface() == surface)
        {
            self.dirty = true;
        }
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        e: KeyEvent,
    ) {
        self.key(e)
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        e: KeyEvent,
    ) {
        self.key(e)
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}
impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}
delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_seat!(App);
delegate_keyboard!(App);
delegate_layer!(App);
delegate_registry!(App);
