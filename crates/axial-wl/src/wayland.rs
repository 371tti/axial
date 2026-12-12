use std::{
    cell::RefCell,
    collections::HashMap,
    error::Error,
    io,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::{
    delegate_compositor, delegate_output, delegate_seat, delegate_xdg_shell,
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, find_popup_root_surface,
    },
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::KeyboardHandle,
        pointer::{AxisFrame, ButtonEvent, CursorImageStatus, Focus, MotionEvent, PointerHandle},
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            EventSource, Interest, Mode as PollMode, Poll, PostAction, Readiness, Token,
            TokenFactory, generic::Generic,
        },
        wayland_server::{
            Client, DataInit, Dispatch, Display, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason, ObjectId, protocol::ProtocolError},
            protocol::{
                wl_buffer, wl_callback, wl_output, wl_seat, wl_shm, wl_shm_pool, wl_surface,
                wl_surface::WlSurface,
            },
        },
    },
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            BufferAssignment, CompositorClientState, CompositorHandler, CompositorState,
            SurfaceAttributes, add_pre_commit_hook, with_states,
        },
        output::OutputHandler,
        shell::xdg::{
            Configure, PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler,
            XdgShellState,
        },
        shm::{
            BufferData, ShmBufferUserData, ShmHandler, ShmPoolUserData, ShmState,
            with_buffer_contents,
        },
        socket::ListeningSocketSource,
    },
};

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

const MAX_SHM_BYTES: usize = 64 * 1024 * 1024;
const MAX_PENDING_SHM_BYTES: usize = 128 * 1024 * 1024;
const MAX_PENDING_FRAME_CALLBACKS: usize = 16_384;
const MAX_CLIENTS: usize = 256;
const MAX_CLIENTS_PER_DISPATCH: usize = 8;
const MAX_CALLBACKS_PER_CLIENT: usize = MAX_PENDING_FRAME_CALLBACKS / MAX_CLIENTS;
const MAX_PROTOCOL_OBJECTS_PER_CLIENT: usize = 4096;
const MAX_SURFACES_PER_CLIENT: usize = 1024;
const MAX_SURFACES: usize = 8192;
const WL_DISPLAY_NO_MEMORY: u32 = 2;

pub struct ShmContent {
    pub width: u32,
    pub height: u32,
    pub format: ShmFormat,
    pub pixels: Vec<u8>,
}

pub enum ShmFormat {
    Argb8888,
    Xrgb8888,
}

pub enum BufferUpdate {
    Unchanged,
    Detached,
    Content(ShmContent),
}

#[derive(Default)]
pub struct FrameCallbacks(Vec<wl_callback::WlCallback>);

impl FrameCallbacks {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn append(&mut self, mut callbacks: Self) {
        self.0.append(&mut callbacks.0);
    }
}

pub struct SurfaceCommit {
    pub surface: WlSurface,
    pub buffer: BufferUpdate,
    pub scale: i32,
    pub transform: wl_output::Transform,
    pub delta: Option<Point<i32, Logical>>,
    pub callbacks: FrameCallbacks,
}

pub enum WlEvent {
    SurfaceCommitted(SurfaceCommit),
    SurfaceDestroyed(WlSurface),
    BufferDestroyed(wl_buffer::WlBuffer),
    ToplevelCreated(ToplevelSurface),
    ToplevelDestroyed(ToplevelSurface),
    ToplevelChanged(ToplevelSurface),
    ConfigureAck(WlSurface, Configure),
    CursorImageChanged(CursorImage),
    PopupDestroyed(PopupSurface),
    MoveRequest(ToplevelSurface, u32, [f64; 2]),
    ResizeRequest(ToplevelSurface, u32, [f64; 2], xdg_toplevel::ResizeEdge),
    ToplevelRequest(ToplevelSurface, ToplevelRequest),
    WindowMenu(
        ToplevelSurface,
        wl_seat::WlSeat,
        Serial,
        smithay::utils::Point<i32, Logical>,
    ),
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
    surfaces: AtomicUsize,
    clients: Arc<AtomicUsize>,
}

struct SurfaceQuota {
    counted: bool,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}

    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {
        self.clients.fetch_sub(1, Ordering::Relaxed);
    }
}

struct ProtocolState {
    compositor: CompositorState,
    shell: XdgShellState,
    shm: ShmState,
    seats: SeatState<Self>,
    popups: PopupManager,
    output_size: (i32, i32),
    events: Vec<WlEvent>,
    pending_buffers: HashMap<ObjectId, wl_buffer::WlBuffer>,
    pending_shm_bytes: usize,
    pending_frame_callbacks: usize,
    surface_count: usize,
}

impl ProtocolState {
    fn interactive_grab(
        &self,
        surface: &ToplevelSurface,
        seat: &wl_seat::WlSeat,
        serial: Serial,
    ) -> Option<(u32, [f64; 2])> {
        let pointer = Seat::<Self>::from_resource(seat)?.get_pointer()?;
        if !pointer.has_grab(serial) {
            return None;
        }
        let start = pointer.grab_start_data()?;
        let focus = &start.focus.as_ref()?.0;
        if focus.client()?.id() != surface.wl_surface().client()?.id() {
            return None;
        }
        Some((start.button, [start.location.x, start.location.y]))
    }

    fn set_pending_buffer(&mut self, surface: ObjectId, buffer: Option<wl_buffer::WlBuffer>) {
        let replaced = match buffer {
            Some(buffer) => self.pending_buffers.insert(surface, buffer),
            None => self.pending_buffers.remove(&surface),
        };
        if let Some(buffer) = replaced {
            self.release_if_unused(&buffer);
        }
    }

    fn finish_buffer_copy(&mut self, surface: &WlSurface, buffer: &wl_buffer::WlBuffer) {
        if self
            .pending_buffers
            .get(&surface.id())
            .is_some_and(|pending| pending == buffer)
        {
            self.pending_buffers.remove(&surface.id());
        }
        self.release_if_unused(buffer);
    }

    fn release_if_unused(&self, buffer: &wl_buffer::WlBuffer) {
        if !self
            .pending_buffers
            .values()
            .any(|pending| pending == buffer)
        {
            buffer.release();
        }
    }
}

impl BufferHandler for ProtocolState {
    fn buffer_destroyed(&mut self, buffer: &wl_buffer::WlBuffer) {
        self.pending_buffers.retain(|_, pending| pending != buffer);
        self.events.push(WlEvent::BufferDestroyed(buffer.clone()));
    }
}

impl CompositorHandler for ProtocolState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        let client = surface.client().expect("new surface has a client");
        let client_state = client.get_data::<ClientState>().unwrap();
        let counted = self.surface_count < MAX_SURFACES
            && client_state.surfaces.load(Ordering::Relaxed) < MAX_SURFACES_PER_CLIENT;
        if counted {
            self.surface_count += 1;
            client_state.surfaces.fetch_add(1, Ordering::Relaxed);
        }
        with_states(surface, |states| {
            states
                .data_map
                .insert_if_missing(|| SurfaceQuota { counted });
        });
        if !counted {
            surface.post_error(
                wl_surface::Error::InvalidSize,
                "client surface limit exceeded",
            );
            return;
        }
        add_pre_commit_hook(surface, |state: &mut Self, _, surface| {
            let assignment = with_states(surface, |states| {
                let mut cached = states.cached_state.get::<SurfaceAttributes>();
                match cached.pending().buffer.as_ref()? {
                    BufferAssignment::Removed => Some(None),
                    BufferAssignment::NewBuffer(buffer) => Some(Some(buffer.clone())),
                }
            });
            if let Some(buffer) = assignment {
                state.set_pending_buffer(surface.id(), buffer);
            }
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        if !with_states(surface, |states| {
            states
                .data_map
                .get::<SurfaceQuota>()
                .is_some_and(|quota| quota.counted)
        }) {
            return;
        }
        self.popups.commit(surface);
        self.popups.cleanup();
        let (assignment, scale, transform, delta, callbacks) = with_states(surface, |states| {
            let mut cached = states.cached_state.get::<SurfaceAttributes>();
            let current = cached.current();
            let assignment = current.buffer.take().map(|buffer| match buffer {
                BufferAssignment::Removed => None,
                BufferAssignment::NewBuffer(buffer) => Some(buffer),
            });
            (
                assignment,
                current.buffer_scale,
                current.buffer_transform,
                current.buffer_delta.take(),
                FrameCallbacks(std::mem::take(&mut current.frame_callbacks)),
            )
        });
        let update = match assignment {
            None => Ok(BufferUpdate::Unchanged),
            Some(None) => Ok(BufferUpdate::Detached),
            Some(Some(buffer)) => {
                let available = MAX_PENDING_SHM_BYTES - self.pending_shm_bytes;
                let update = copy_shm(&buffer, available).map(|content| {
                    self.pending_shm_bytes += content.pixels.len();
                    BufferUpdate::Content(content)
                });
                self.finish_buffer_copy(surface, &buffer);
                update
            }
        };
        match update {
            Ok(buffer) => {
                if self
                    .pending_frame_callbacks
                    .checked_add(callbacks.len())
                    .is_none_or(|count| count > MAX_PENDING_FRAME_CALLBACKS)
                {
                    surface.post_error(
                        wl_surface::Error::InvalidSize,
                        "too many frame callbacks in one dispatch",
                    );
                    return;
                }
                self.pending_frame_callbacks += callbacks.len();
                self.events.push(WlEvent::SurfaceCommitted(SurfaceCommit {
                    surface: surface.clone(),
                    buffer,
                    scale,
                    transform,
                    delta,
                    callbacks,
                }));
            }
            Err(_) => surface.post_error(
                smithay::reexports::wayland_server::protocol::wl_surface::Error::InvalidSize,
                "invalid or unsupported SHM buffer",
            ),
        }
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        self.set_pending_buffer(surface.id(), None);
        let counted = with_states(surface, |states| {
            states
                .data_map
                .get::<SurfaceQuota>()
                .is_some_and(|quota| quota.counted)
        });
        if counted {
            self.surface_count -= 1;
            if let Some(client) = surface.client() {
                if let Some(state) = client.get_data::<ClientState>() {
                    state.surfaces.fetch_sub(1, Ordering::Relaxed);
                }
            }
        }
        self.popups.cleanup();
        self.events.push(WlEvent::SurfaceDestroyed(surface.clone()));
    }
}

enum CopyError {
    Access,
    InvalidLayout,
    UnsupportedFormat,
    TooLarge,
    Allocation,
}

fn copy_shm(buffer: &wl_buffer::WlBuffer, limit: usize) -> Result<ShmContent, CopyError> {
    with_buffer_contents(buffer, |source, source_len, data| {
        copy_shm_bytes(source, source_len, data, limit)
    })
    .map_err(|_| CopyError::Access)?
}

fn copy_shm_bytes(
    source: *const u8,
    source_len: usize,
    data: BufferData,
    limit: usize,
) -> Result<ShmContent, CopyError> {
    let width: usize = data
        .width
        .try_into()
        .map_err(|_| CopyError::InvalidLayout)?;
    let height: usize = data
        .height
        .try_into()
        .map_err(|_| CopyError::InvalidLayout)?;
    let stride: usize = data
        .stride
        .try_into()
        .map_err(|_| CopyError::InvalidLayout)?;
    let offset: usize = data
        .offset
        .try_into()
        .map_err(|_| CopyError::InvalidLayout)?;
    let row_bytes = width.checked_mul(4).ok_or(CopyError::InvalidLayout)?;
    let bytes = row_bytes
        .checked_mul(height)
        .ok_or(CopyError::InvalidLayout)?;
    if width == 0 || height == 0 || stride < row_bytes || bytes > MAX_SHM_BYTES || bytes > limit {
        return Err(if bytes > MAX_SHM_BYTES || bytes > limit {
            CopyError::TooLarge
        } else {
            CopyError::InvalidLayout
        });
    }
    let last_row = (height - 1)
        .checked_mul(stride)
        .and_then(|n| offset.checked_add(n))
        .and_then(|n| n.checked_add(row_bytes))
        .ok_or(CopyError::InvalidLayout)?;
    if last_row > source_len {
        return Err(CopyError::InvalidLayout);
    }
    let format = match data.format {
        wl_shm::Format::Argb8888 => ShmFormat::Argb8888,
        wl_shm::Format::Xrgb8888 => ShmFormat::Xrgb8888,
        _ => return Err(CopyError::UnsupportedFormat),
    };
    let mut pixels = Vec::<u8>::new();
    pixels
        .try_reserve_exact(bytes)
        .map_err(|_| CopyError::Allocation)?;
    // SAFETY: reservation succeeded and every byte is written below before the vector is read.
    unsafe { pixels.set_len(bytes) };
    for y in 0..height {
        // SAFETY: checked offset and stride keep this row within the mapped SHM pool.
        unsafe {
            std::ptr::copy_nonoverlapping(
                source.add(offset + y * stride),
                pixels.as_mut_ptr().add(y * row_bytes),
                row_bytes,
            )
        };
    }
    Ok(ShmContent {
        width: width as u32,
        height: height as u32,
        format,
        pixels,
    })
}

impl ShmHandler for ProtocolState {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl SeatHandler for ProtocolState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn focus_changed(&mut self, _seat: &Seat<Self>, _focused: Option<&WlSurface>) {}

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

impl XdgShellHandler for ProtocolState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelCreated(surface));
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        self.popups
            .track_popup(surface.clone().into())
            .expect("popup parent is live");
        let geometry =
            positioner.get_unconstrained_geometry(Rectangle::from_size(self.output_size.into()));
        surface.with_pending_state(|state| {
            state.positioner = positioner;
            state.geometry = geometry;
        });
        surface
            .send_configure()
            .expect("initial popup configure is valid");
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let popup = PopupKind::from(surface);
        let Ok(root) = find_popup_root_surface(&popup) else {
            return;
        };
        let Some(seat) = Seat::<Self>::from_resource(&seat) else {
            return;
        };
        let Ok(grab) = self.popups.grab_popup(root, popup, &seat, serial) else {
            return;
        };
        seat.get_keyboard()
            .expect("seat keyboard is available")
            .set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        seat.get_pointer()
            .expect("seat pointer is available")
            .set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Clear);
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.positioner = positioner;
            state.geometry = positioner
                .get_unconstrained_geometry(Rectangle::from_size(self.output_size.into()));
        });
        surface.send_repositioned(token);
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        if let Some((button, pointer)) = self.interactive_grab(&surface, &seat, serial) {
            self.events
                .push(WlEvent::MoveRequest(surface, button, pointer));
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        if let Some((button, pointer)) = self.interactive_grab(&surface, &seat, serial) {
            self.events
                .push(WlEvent::ResizeRequest(surface, button, pointer, edges));
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        output: Option<wl_output::WlOutput>,
    ) {
        self.events.push(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Fullscreen(output),
        ));
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.events
            .push(WlEvent::ToplevelRequest(surface, ToplevelRequest::Maximize));
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Unmaximize,
        ));
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelRequest(
            surface,
            ToplevelRequest::Unfullscreen,
        ));
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        self.events
            .push(WlEvent::ToplevelRequest(surface, ToplevelRequest::Minimize));
    }

    fn show_window_menu(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        location: smithay::utils::Point<i32, Logical>,
    ) {
        self.events
            .push(WlEvent::WindowMenu(surface, seat, serial, location));
    }

    fn ack_configure(&mut self, surface: WlSurface, configure: Configure) {
        self.events.push(WlEvent::ConfigureAck(surface, configure));
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelDestroyed(surface));
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        self.popups.cleanup();
        self.events.push(WlEvent::PopupDestroyed(surface));
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelChanged(surface));
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelChanged(surface));
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        self.events.push(WlEvent::ToplevelChanged(surface));
    }
}

delegate_compositor!(ProtocolState);
delegate_output!(ProtocolState);
delegate_seat!(ProtocolState);
smithay::reexports::wayland_server::delegate_global_dispatch!(
    ProtocolState: [wl_shm::WlShm: ()] => ShmState
);
smithay::reexports::wayland_server::delegate_dispatch!(
    ProtocolState: [wl_buffer::WlBuffer: ShmBufferUserData] => ShmState
);
delegate_xdg_shell!(ProtocolState);

impl Dispatch<wl_shm::WlShm, (), ProtocolState> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        shm: &wl_shm::WlShm,
        request: wl_shm::Request,
        data: &(),
        display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm::Request::CreatePool { size, .. } = &request
            && (*size <= 0 || *size as usize > MAX_SHM_BYTES)
        {
            shm.post_error(
                wl_shm::Error::InvalidStride,
                "wl_shm_pool size exceeds Axial limit",
            );
            return;
        }

        <ShmState as Dispatch<wl_shm::WlShm, (), Self>>::request(
            state, client, shm, request, data, display, data_init,
        );
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ShmPoolUserData, ProtocolState> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        pool: &wl_shm_pool::WlShmPool,
        request: wl_shm_pool::Request,
        data: &ShmPoolUserData,
        display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm_pool::Request::Resize { size } = &request
            && (*size <= 0 || *size as usize > MAX_SHM_BYTES)
        {
            pool.post_error(
                wl_shm::Error::InvalidFd,
                "wl_shm_pool size exceeds Axial limit",
            );
            return;
        }

        <ShmState as Dispatch<wl_shm_pool::WlShmPool, ShmPoolUserData, Self>>::request(
            state, client, pool, request, data, display, data_init,
        );
    }
}

pub struct WaylandDisplaySource {
    source: Generic<Display<ProtocolState>>,
    state: Rc<RefCell<ProtocolState>>,
    next_client: usize,
}

#[derive(Clone)]
pub struct WaylandControl {
    display: DisplayHandle,
    state: Rc<RefCell<ProtocolState>>,
    keyboard: KeyboardHandle<ProtocolState>,
    pointer: PointerHandle<ProtocolState>,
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
        let shell = XdgShellState::new::<ProtocolState>(&handle);
        let shm = ShmState::new::<ProtocolState>(&handle, vec![]);
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(&handle, "seat0");
        let keyboard = seat.add_keyboard(Default::default(), 25, 600)?;
        let pointer = seat.add_pointer();
        let state = ProtocolState {
            compositor,
            shell,
            shm,
            seats,
            popups: PopupManager::default(),
            output_size: (width, height),
            events: Vec::new(),
            pending_buffers: HashMap::new(),
            pending_shm_bytes: 0,
            pending_frame_callbacks: 0,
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

impl WaylandControl {
    pub fn focus(&mut self, surface: Option<WlSurface>) {
        self.keyboard.set_focus(
            &mut self.state.borrow_mut(),
            surface,
            SERIAL_COUNTER.next_serial(),
        );
    }

    pub fn keyboard_input(
        &mut self,
        key: smithay::backend::input::Keycode,
        state: smithay::backend::input::KeyState,
        time: u32,
        forward: bool,
    ) -> io::Result<()> {
        use smithay::input::keyboard::FilterResult;
        self.keyboard.input(
            &mut self.state.borrow_mut(),
            key,
            state,
            SERIAL_COUNTER.next_serial(),
            time,
            |_, _, _| {
                if forward {
                    FilterResult::Forward
                } else {
                    FilterResult::Intercept(())
                }
            },
        );
        self.display.flush_clients()
    }

    pub fn pointer_motion(
        &mut self,
        position: [f64; 2],
        target: Option<(WlSurface, [f64; 2])>,
        time: u32,
    ) -> io::Result<()> {
        let location = Point::<f64, Logical>::from((position[0], position[1]));
        let focus = target.map(|(surface, origin)| {
            (surface, Point::<f64, Logical>::from((origin[0], origin[1])))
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
        drop(state);
        self.display.flush_clients()
    }

    pub fn pointer_button(&mut self, button: u32, pressed: bool, time: u32) -> io::Result<()> {
        let mut state = self.state.borrow_mut();
        self.pointer.button(
            &mut state,
            &ButtonEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time,
                button,
                state: if pressed {
                    smithay::backend::input::ButtonState::Pressed
                } else {
                    smithay::backend::input::ButtonState::Released
                },
            },
        );
        self.pointer.frame(&mut state);
        drop(state);
        self.display.flush_clients()
    }

    pub fn pointer_axis(&mut self, frame: AxisFrame) -> io::Result<()> {
        let mut state = self.state.borrow_mut();
        self.pointer.axis(&mut state, frame);
        self.pointer.frame(&mut state);
        drop(state);
        self.display.flush_clients()
    }

    pub fn pointer_is_grabbed(&self) -> bool {
        self.pointer.is_grabbed()
    }

    pub fn keyboard_is_grabbed(&self) -> bool {
        self.keyboard.is_grabbed()
    }

    pub fn configure(
        &mut self,
        surface: &ToplevelSurface,
        size: Option<[u32; 2]>,
        maximized: Option<bool>,
        fullscreen: Option<bool>,
    ) -> Result<(), Box<dyn Error>> {
        let size = size
            .map(|[width, height]| {
                if width == 0 || height == 0 {
                    return Err(Box::<dyn Error>::from(
                        "configured window extent must be nonzero",
                    ));
                }
                Ok((i32::try_from(width)?, i32::try_from(height)?).into())
            })
            .transpose()?;
        surface.with_pending_state(|state| {
            state.size = size;
            if let Some(maximized) = maximized {
                if maximized {
                    state.states.set(xdg_toplevel::State::Maximized);
                } else {
                    state.states.unset(xdg_toplevel::State::Maximized);
                }
            }
            if let Some(fullscreen) = fullscreen {
                if fullscreen {
                    state.states.set(xdg_toplevel::State::Fullscreen);
                } else {
                    state.states.unset(xdg_toplevel::State::Fullscreen);
                }
            }
        });
        surface.send_configure();
        self.display.flush_clients()?;
        Ok(())
    }

    pub fn close(&mut self, surface: &ToplevelSurface) -> io::Result<()> {
        surface.send_close();
        self.display.flush_clients()
    }

    pub fn frame_done(&mut self, callbacks: FrameCallbacks, timestamp_ms: u32) -> io::Result<()> {
        for callback in callbacks.0 {
            callback.done(timestamp_ms);
        }
        self.display.flush_clients()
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
                            backend.kill_client(
                                client,
                                DisconnectReason::ProtocolError(ProtocolError {
                                    code: WL_DISPLAY_NO_MEMORY,
                                    object_id: 1,
                                    object_interface: "wl_display".into(),
                                    message: "Wayland resource limit exceeded".into(),
                                }),
                            );
                        }
                    }
                    *next_client = (start + count) % clients.len();
                }
                let events = std::mem::take(&mut state.events);
                state.pending_shm_bytes = 0;
                state.pending_frame_callbacks = 0;
                events
            };
            callback(events, &mut ());
            display.flush_clients()?;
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
                surfaces: AtomicUsize::new(0),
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
