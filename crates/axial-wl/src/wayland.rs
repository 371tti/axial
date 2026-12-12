mod shm;
mod surface;
mod xdg;

pub use shm::{ShmContent, ShmFormat};
pub use surface::{BufferUpdate, SurfaceCommit, surface_position};

use std::{
    cell::RefCell,
    error::Error,
    io,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use smithay::{
    backend::input::{ButtonState, KeyState, Keycode},
    delegate_data_device, delegate_output, delegate_seat,
    desktop::{PopupGrab, PopupManager},
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::{FilterResult, KeyboardHandle},
        pointer::{
            AxisFrame, ButtonEvent, ClickGrab, CursorImageStatus, MotionEvent, PointerHandle,
        },
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            EventSource, Interest, Mode as PollMode, Poll, PostAction, Readiness, Token,
            TokenFactory, generic::Generic,
        },
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Client, Display, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason, protocol::ProtocolError},
            protocol::{wl_output, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, SERIAL_COUNTER, Serial},
    wayland::{
        compositor::{CompositorClientState, CompositorState, with_states},
        output::OutputHandler,
        selection::{
            SelectionHandler,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                set_data_device_focus,
            },
        },
        shell::xdg::{Configure, PopupSurface, ToplevelSurface, XdgShellState},
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};

#[derive(Clone, Copy)]
pub struct OutputMode {
    pub width: u32,
    pub height: u32,
    pub refresh_millihz: u32,
}

pub enum CursorImage {
    Default,
    Hidden,
    Surface(WlSurface, [i32; 2]),
}

const MAX_CLIENTS: usize = 256;
const MAX_CLIENTS_PER_DISPATCH: usize = 8;
const MAX_CALLBACKS_PER_CLIENT: usize = 64;
const MAX_PROTOCOL_OBJECTS_PER_CLIENT: usize = 4096;
const WL_DISPLAY_NO_MEMORY: u32 = 2;

pub enum WlEvent {
    SurfaceCommitted(SurfaceCommit),
    SurfaceDestroyed(WlSurface),
    SubsurfaceDestroyed(WlSurface),
    ToplevelCreated(ToplevelSurface),
    ToplevelDestroyed(ToplevelSurface),
    ToplevelChanged(ToplevelSurface),
    ConfigureAck(WlSurface, Configure),
    CursorImageChanged(CursorImage),
    PopupDestroyed(PopupSurface),
    MoveRequest(ToplevelSurface, u32, [f64; 2]),
    ResizeRequest(ToplevelSurface, u32, [f64; 2], xdg_toplevel::ResizeEdge),
    ToplevelRequest(ToplevelSurface, ToplevelRequest),
}

pub enum ToplevelRequest {
    Maximize,
    Unmaximize,
    Fullscreen(Option<wl_output::WlOutput>),
    Unfullscreen,
    Minimize,
}

struct ClientState {
    compositor: CompositorClientState,
    surfaces: Arc<AtomicUsize>,
    clients: Arc<AtomicUsize>,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}

    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {
        self.clients.fetch_sub(1, Ordering::Relaxed);
    }
}

struct ProtocolState {
    display: DisplayHandle,
    compositor: CompositorState,
    shell: XdgShellState,
    shm: ShmState,
    data_device: DataDeviceState,
    seats: SeatState<Self>,
    popups: PopupManager,
    popup_grab: Option<(Seat<Self>, PopupGrab<Self>)>,
    output_size: (i32, i32),
    events: Vec<WlEvent>,
    shm_leases: shm::ShmLeases,
    child_updates: Vec<surface::ChildUpdate>,
    surface_count: usize,
    surface_requests: usize,
    last_press: Option<(Serial, WlSurface)>,
}

delegate_output!(ProtocolState);
delegate_seat!(ProtocolState);
impl SeatHandler for ProtocolState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        self.last_press = None;
        set_data_device_focus(&self.display, seat, focused.and_then(Resource::client));
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        let image = match image {
            CursorImageStatus::Hidden => CursorImage::Hidden,
            CursorImageStatus::Named(_) => CursorImage::Default,
            CursorImageStatus::Surface(surface) => {
                let hotspot = with_states(&surface, |states| {
                    states
                        .data_map
                        .get::<smithay::input::pointer::CursorImageSurfaceData>()
                        .unwrap()
                        .lock()
                        .unwrap()
                        .hotspot
                });
                CursorImage::Surface(surface, [hotspot.x, hotspot.y])
            }
        };
        self.events.push(WlEvent::CursorImageChanged(image));
    }
}

impl OutputHandler for ProtocolState {}

impl SelectionHandler for ProtocolState {
    type SelectionUserData = ();
}

impl DataDeviceHandler for ProtocolState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device
    }
}

impl ClientDndGrabHandler for ProtocolState {}
impl ServerDndGrabHandler for ProtocolState {}

delegate_data_device!(ProtocolState);

pub struct WaylandDisplaySource {
    source: Generic<Display<ProtocolState>>,
    state: Rc<RefCell<ProtocolState>>,
    next_client: usize,
}

pub struct WaylandControl {
    display: DisplayHandle,
    state: Rc<RefCell<ProtocolState>>,
    keyboard: KeyboardHandle<ProtocolState>,
    pointer: PointerHandle<ProtocolState>,
    output: Output,
    frames: surface::Frames,
}

pub struct WaylandClientSource {
    source: ListeningSocketSource,
    display: DisplayHandle,
    client_count: Arc<AtomicUsize>,
}

impl WaylandDisplaySource {
    pub fn new(
        mode: OutputMode,
    ) -> Result<(Self, WaylandClientSource, WaylandControl), Box<dyn Error>> {
        let width: i32 = mode.width.try_into()?;
        let height: i32 = mode.height.try_into()?;
        let refresh: i32 = mode.refresh_millihz.try_into()?;
        if width <= 0 || height <= 0 || refresh <= 0 {
            return Err("Wayland output mode must be positive".into());
        }

        let display = Display::<ProtocolState>::new()?;
        let handle = display.handle();
        let output = Output::new(
            "Axial-1".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Axial".into(),
                model: "Output".into(),
            },
        );
        let output_mode = Mode {
            size: (width, height).into(),
            refresh,
        };
        output.set_preferred(output_mode);
        output.change_current_state(
            Some(output_mode),
            Some(smithay::utils::Transform::Normal),
            Some(Scale::Integer(1)),
            Some((0, 0).into()),
        );
        output.create_global::<ProtocolState>(&handle);

        let compositor = CompositorState::new::<ProtocolState>(&handle);
        let shell = XdgShellState::new_with_capabilities::<ProtocolState>(
            &handle,
            [
                xdg_toplevel::WmCapabilities::Maximize,
                xdg_toplevel::WmCapabilities::Fullscreen,
                xdg_toplevel::WmCapabilities::Minimize,
            ],
        );
        let shm = ShmState::new::<ProtocolState>(&handle, vec![]);
        let data_device = DataDeviceState::new::<ProtocolState>(&handle);
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(&handle, "seat0");
        let keyboard = seat.add_keyboard(Default::default(), 25, 600)?;
        let pointer = seat.add_pointer();
        let state = ProtocolState {
            display: handle.clone(),
            compositor,
            shell,
            shm,
            data_device,
            seats,
            popups: PopupManager::default(),
            popup_grab: None,
            output_size: (width, height),
            events: Vec::new(),
            shm_leases: Default::default(),
            surface_requests: 0,
            last_press: None,
            child_updates: Vec::new(),
            surface_count: 0,
        };
        let state = Rc::new(RefCell::new(state));
        let socket = ListeningSocketSource::new_auto()?;
        let client_count = Arc::new(AtomicUsize::new(0));
        let control = WaylandControl {
            display: handle.clone(),
            state: state.clone(),
            keyboard,
            pointer,
            output,
            frames: Default::default(),
        };
        let clients = WaylandClientSource {
            source: socket,
            display: handle,
            client_count,
        };
        Ok((
            Self {
                source: Generic::new(display, Interest::READ, PollMode::Level),
                state,
                next_client: 0,
            },
            clients,
            control,
        ))
    }
}

fn no_memory(message: &str) -> DisconnectReason {
    DisconnectReason::ProtocolError(ProtocolError {
        code: WL_DISPLAY_NO_MEMORY,
        object_id: 1,
        object_interface: "wl_display".into(),
        message: message.into(),
    })
}

impl WaylandControl {
    pub fn reject(surface: &WlSurface, message: &str) {
        if let Some(handle) = surface.handle().upgrade()
            && let Ok(client) = handle.get_client(surface.id())
        {
            handle.kill_client(client, no_memory(message));
        }
    }

    pub fn take_events(&mut self) -> Vec<WlEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.display.flush_clients()
    }

    pub fn focus(&mut self, surface: Option<WlSurface>) {
        self.keyboard.set_focus(
            &mut self.state.borrow_mut(),
            surface,
            SERIAL_COUNTER.next_serial(),
        );
    }

    pub fn keyboard_focus(&self) -> Option<WlSurface> {
        self.keyboard.current_focus()
    }

    pub fn keyboard_input(&mut self, key: Keycode, key_state: KeyState, time: u32, forward: bool) {
        let serial = SERIAL_COUNTER.next_serial();
        let mut state = self.state.borrow_mut();
        self.keyboard
            .input(&mut state, key, key_state, serial, time, |_, _, _| {
                if forward {
                    FilterResult::Forward
                } else {
                    FilterResult::Intercept(())
                }
            });
        if forward && key_state == KeyState::Pressed {
            state.last_press = self.keyboard.current_focus().map(|focus| (serial, focus));
        }
    }

    fn implicit_grab(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.pointer
            .with_grab(|_, grab| {
                if grab.is::<ClickGrab<ProtocolState>>() {
                    grab.start_data().focus.clone()
                } else {
                    None
                }
            })
            .flatten()
    }

    pub fn implicit_grab_surface(&self) -> Option<WlSurface> {
        self.implicit_grab().map(|(surface, _)| surface)
    }

    pub fn pointer_motion(
        &mut self,
        position: [f64; 2],
        target: Option<(WlSurface, [f64; 2])>,
        time: u32,
    ) {
        let mut location = Point::<f64, Logical>::from((position[0], position[1]));
        let focus = target.map(|(surface, [x, y])| {
            let local = Point::from((x, y));
            // ClickGrab reuses its original focus offset, even after a scale
            // or placement change. Preserve the surface-local coordinates.
            if let Some((grab, origin)) = self.implicit_grab()
                && surface == grab
            {
                location = origin + local;
            }
            (surface, location - local)
        });
        let mut state = self.state.borrow_mut();
        self.pointer.motion(
            &mut state,
            focus,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        self.pointer.frame(&mut state);
    }

    pub fn pointer_button(&mut self, button: u32, pressed: bool, time: u32) {
        let mut state = self.state.borrow_mut();
        let serial = SERIAL_COUNTER.next_serial();
        self.pointer.button(
            &mut state,
            &ButtonEvent {
                serial,
                time,
                button,
                state: if pressed {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                },
            },
        );
        self.pointer.frame(&mut state);
        if pressed {
            state.last_press = self.pointer.current_focus().map(|focus| (serial, focus));
        }
    }

    pub fn pointer_axis(&mut self, frame: AxisFrame) {
        let mut state = self.state.borrow_mut();
        self.pointer.axis(&mut state, frame);
        self.pointer.frame(&mut state);
    }

    pub fn pointer_is_grabbed(&self) -> bool {
        self.pointer.is_grabbed()
    }

    pub fn pointer_focus(&self) -> Option<WlSurface> {
        self.pointer.current_focus()
    }

    pub fn keyboard_is_grabbed(&self) -> bool {
        self.keyboard.is_grabbed()
    }
}

impl EventSource for WaylandDisplaySource {
    type Event = Vec<WlEvent>;
    type Metadata = ();
    type Ret = ();
    type Error = io::Error;

    fn process_events<F>(
        &mut self,
        readiness: Readiness,
        token: Token,
        mut callback: F,
    ) -> Result<PostAction, io::Error>
    where
        F: FnMut(Vec<WlEvent>, &mut ()),
    {
        let source = &mut self.source;
        let state = &self.state;
        let next_client = &mut self.next_client;
        source.process_events(readiness, token, |_, display| {
            // The display stays in Generic for its full registration lifetime.
            let display = unsafe { display.get_mut() };
            let events = {
                let mut state = state.borrow_mut();
                let mut clients = Vec::new();
                let backend = display.handle().backend_handle();
                backend.with_all_clients(|client| clients.push(client));
                if !clients.is_empty() {
                    let start = *next_client % clients.len();
                    let count = clients.len().min(MAX_CLIENTS_PER_DISPATCH);
                    for offset in 0..count {
                        let client = clients[(start + offset) % clients.len()].clone();
                        state.surface_requests = 0;
                        let _ = display
                            .backend()
                            .dispatch_single_client(&mut *state, client.clone());
                        let mut object_count = 0;
                        let mut callback_count = 0;
                        let _ = backend.with_all_objects_for(client.clone(), |object| {
                            object_count += 1;
                            callback_count += usize::from(object.interface().name == "wl_callback");
                        });
                        if object_count > MAX_PROTOCOL_OBJECTS_PER_CLIENT
                            || callback_count > MAX_CALLBACKS_PER_CLIENT
                        {
                            backend
                                .kill_client(client, no_memory("Wayland resource limit exceeded"));
                        }
                    }
                    *next_client = (start + count) % clients.len();
                }
                std::mem::take(&mut state.events)
            };
            callback(events, &mut ());
            Ok(PostAction::Continue)
        })
    }

    fn register(
        &mut self,
        poll: &mut Poll,
        factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.source.register(poll, factory)
    }

    fn reregister(
        &mut self,
        poll: &mut Poll,
        factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.source.reregister(poll, factory)
    }

    fn unregister(&mut self, poll: &mut Poll) -> smithay::reexports::calloop::Result<()> {
        self.source.unregister(poll)
    }
}

impl WaylandClientSource {
    pub fn socket_name(&self) -> &std::ffi::OsStr {
        self.source.socket_name()
    }
}

impl EventSource for WaylandClientSource {
    type Event = Client;
    type Metadata = ();
    type Ret = ();
    type Error = io::Error;

    fn process_events<F>(
        &mut self,
        readiness: Readiness,
        token: Token,
        mut callback: F,
    ) -> Result<PostAction, io::Error>
    where
        F: FnMut(Client, &mut ()),
    {
        let socket = &mut self.source;
        let display = &mut self.display;
        let client_count = &self.client_count;
        let mut insert_error = None;
        let result = socket.process_events(readiness, token, |stream, _| {
            if client_count.load(Ordering::Relaxed) >= MAX_CLIENTS {
                return;
            }
            let data = ClientState {
                compositor: CompositorClientState::default(),
                surfaces: Arc::default(),
                clients: client_count.clone(),
            };
            match display.insert_client(stream, Arc::new(data)) {
                Ok(client) => {
                    client_count.fetch_add(1, Ordering::Relaxed);
                    callback(client, &mut ());
                }
                Err(error) => insert_error = Some(error),
            }
        });
        result?;
        if let Some(error) = insert_error {
            return Err(error);
        }
        Ok(PostAction::Continue)
    }

    fn register(
        &mut self,
        poll: &mut Poll,
        factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.source.register(poll, factory)
    }

    fn reregister(
        &mut self,
        poll: &mut Poll,
        factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.source.reregister(poll, factory)
    }

    fn unregister(&mut self, poll: &mut Poll) -> smithay::reexports::calloop::Result<()> {
        self.source.unregister(poll)
    }
}
