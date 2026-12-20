use axial_management::{Plan, Reply, State};
use axial_wm::command::{Candidate, complete_command, resolve};
use smithay_client_toolkit::reexports::{
    calloop::{EventLoop, channel},
    calloop_wayland_source::WaylandSource,
};
use std::{io, num::NonZeroU32, thread};
mod clipboard;
mod config;
mod draw;
mod editor;
pub mod pages;
use config::{Action, Config};
use editor::{Editor, Line};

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
const VISIBLE_ROWS: usize = 6;

pub use config::EXAMPLE;

pub fn command_help(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "call" => "Bring windows here and arrange them",
        "move" => "Move the viewport to a window",
        "place" => "Position a window at World coordinates X Y",
        "resize" => "Set width and optional height, or use full",
        "maximize" => "Toggle maximization",
        "fullscreen" => "Toggle fullscreen",
        "minimize" => "Hide a window",
        "restore" => "Show a window or restore its size",
        "close" => "Ask a window to close",
        "disconnect" => "Disconnect the client and all its windows",
        "kill" => "Terminate the client and all its windows",
        "info" => "Show Axial version and project information",
        "settings" => "Edit appearance, motion, viewport and input",
        "reload" => "Reload the running session’s settings",
        _ => return None,
    })
}

pub fn ui_style() -> Result<axial_management::UiStyle, Box<dyn std::error::Error>> {
    Ok(Config::load(None)?.style)
}

pub fn check_config(file: Option<&std::path::Path>) -> Result<(), Box<dyn std::error::Error>> {
    Config::load(file).map(drop)
}

pub fn run(
    initial: String,
    output_name: String,
    seat_name: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::load(None)?;
    let mut editor = Editor::default();
    editor.line = Line::new(initial);
    editor.auto_pairs = config.completion;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shell = LayerShell::bind(&globals, &qh).map_err(|_| "zwlr_layer_shell_v1 unavailable")?;
    let shm = Shm::bind(&globals, &qh)?;
    let pool = SlotPool::new((WIDTH * HEIGHT * 4) as usize, &shm)?;
    let mut events: EventLoop<'static, App> = EventLoop::try_new()?;
    let clipboard = clipboard::Clipboard::new(globals.bind(&qh, 1..=3, ())?, qh.clone(), &events);
    let mut app = App {
        clipboard,
        loop_handle: events.handle(),
        config,
        editor,
        seat_name,
        recent: Vec::new(),
        cycling: None,
        modifiers: Modifiers::default(),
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
        state: None,
        plan: None,
        diagnostic: None,
        candidates: Vec::new(),
        selected: 0,
        first_row: 0,
        dirty: true,
        pending: false,
        ipc_error: None,
    };
    queue.roundtrip(&mut app)?;
    let output = app
        .outputs
        .outputs()
        .find(|out| {
            app.outputs.info(out).and_then(|info| info.name).as_deref() == Some(&output_name)
        })
        .ok_or_else(|| format!("Wayland output {output_name:?} is unavailable"))?;
    let surface = compositor.create_surface(&qh);
    let layer = shell.create_layer_surface(
        &qh,
        surface,
        Layer::Overlay,
        Some("axial-wmc"),
        Some(&output),
    );
    // With no anchors the compositor centers this fixed-size overlay.
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    let (w, h) = app
        .outputs
        .info(&output)
        .and_then(|o| o.logical_size)
        .map_or((WIDTH, HEIGHT), |(w, h)| {
            (WIDTH.min(w as u32), HEIGHT.min(h as u32))
        });
    layer.set_size(w, h);
    layer.commit();
    app.layer = Some(layer);

    WaylandSource::new(conn, queue).insert(events.handle())?;
    let (tx, rx) = channel::channel();
    events.handle().insert_source(rx, |event, _, app| {
        match event {
            channel::Event::Msg(Reply::Context {
                mut history,
                recent,
            }) => {
                history.truncate(app.config.history_limit);
                app.editor.history = history;
                app.recent = recent;
            }
            channel::Event::Msg(Reply::Palette(palette)) => app.config.desktop = palette,
            channel::Event::Msg(Reply::State(state)) => {
                app.cycling = None;
                app.state = Some(state);
            }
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
                    eprintln!("axial-ui: {error}");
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
    clipboard: clipboard::Clipboard,
    loop_handle: smithay_client_toolkit::reexports::calloop::LoopHandle<'static, App>,
    config: Config,
    editor: Editor,
    seat_name: String,
    recent: Vec<u64>,
    cycling: Option<Line>,
    modifiers: Modifiers,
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
    state: Option<State>,
    plan: Option<Plan>,
    diagnostic: Option<String>,
    candidates: Vec<Candidate>,
    selected: usize,
    first_row: usize,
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
        let line = &self.editor.line;
        if self.cycling.is_none() {
            self.selected = 0;
            self.first_row = 0;
            self.candidates.clear();
            if self.config.completion {
                self.candidates =
                    complete_command(&line.text, line.cursor, &state.windows, &self.recent);
            }
        }
        self.diagnostic = self.ipc_error.clone();
        self.plan = resolve(&line.text, state)
            .map_err(|e| {
                if self.diagnostic.is_none()
                    && !axial_wm::command::commands().any(|name| name.starts_with(line.text.trim()))
                {
                    self.diagnostic = Some(e)
                }
            })
            .ok();
    }

    fn key(&mut self, event: KeyEvent) {
        if self.pending {
            return;
        }
        let action = self.config.action(event.keysym, self.modifiers);
        match action {
            Some(Action::Cancel) => {
                self.closed = true;
                return;
            }
            Some(Action::Apply) => {
                if !self.dirty
                    && let Some(plan) = &self.plan
                {
                    let request = axial_management::Execution {
                        revision: plan.revision,
                        command: self.editor.line.text.clone(),
                        history_limit: self.config.history_limit,
                    };
                    match axial_management::send(io::stdout().lock(), &request) {
                        Ok(()) => self.pending = true,
                        Err(error) => {
                            self.ipc_error = Some(error.to_string());
                            self.dirty = true;
                        }
                    }
                }
                return;
            }
            Some(Action::Next | Action::Previous) => {
                if self.dirty {
                    self.rebuild();
                }
                let n = self.candidates.len();
                if n == 0 {
                    return;
                }
                let backwards = action == Some(Action::Previous);
                if let Some(original) = &self.cycling {
                    self.selected = (self.selected + if backwards { n - 1 } else { 1 }) % n;
                    self.editor.line = original.clone();
                } else {
                    self.selected = if backwards { n - 1 } else { 0 };
                    self.cycling = (n > 1).then(|| self.editor.line.clone());
                }
                self.first_row = self.first_row.clamp(
                    self.selected.saturating_sub(VISIBLE_ROWS - 1),
                    self.selected,
                );
                let c = &self.candidates[self.selected];
                self.editor.replace(c.range.clone(), &c.reference);
                self.ipc_error = None;
            }
            None if event.utf8.as_deref().is_none_or(str::is_empty)
                || self.modifiers.ctrl
                || self.modifiers.alt
                || self.modifiers.logo =>
            {
                return;
            }
            Some(Action::Copy | Action::Cut) => {
                let selection = self.editor.line.selection();
                if selection.is_empty() {
                    return;
                }
                self.clipboard
                    .copy(&self.editor.line.text[selection.clone()]);
                if action == Some(Action::Cut) {
                    self.cycling = None;
                    self.editor.replace(selection, "");
                }
            }
            Some(Action::Paste) => {
                self.ipc_error = self
                    .clipboard
                    .paste(self.editor.line.clone())
                    .err()
                    .map(|e| e.to_string());
            }
            _ => {
                self.cycling = None;
                self.editor.edit(
                    action,
                    event.utf8.as_deref(),
                    self.modifiers.shift,
                    self.modifiers.ctrl,
                );
                self.ipc_error = None;
            }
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
            && self.seat.info(&seat).and_then(|info| info.name).as_deref()
                == Some(self.seat_name.as_str())
        {
            self.keyboard = self
                .seat
                .get_keyboard_with_repeat(
                    qh,
                    &seat,
                    None,
                    self.loop_handle.clone(),
                    Box::new(|app, _, key| app.key(key)),
                )
                .ok();
            if self.keyboard.is_some() {
                self.clipboard.device = Some(self.clipboard.manager.get_data_device(&seat, qh, ()));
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
        serial: u32,
        e: KeyEvent,
    ) {
        self.clipboard.serial = serial;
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
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = modifiers;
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
