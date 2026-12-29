// Stateless globals only bind a resource. Keep visibility policy at each registration.
macro_rules! bind_global {
    ($ty:ty $(, |$client:ident| $visible:expr)?) => {
        impl smithay::reexports::wayland_server::GlobalDispatch<$ty, ()> for ProtocolState {
            $(fn can_view($client: Client, _: &()) -> bool {
                $visible
            })?

            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                id: smithay::reexports::wayland_server::New<$ty>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                init.init(id, ());
            }
        }
    };
}

// Delegate only resources without request handling or destruction side effects.
struct Ignore;
impl<I: Resource, D> Dispatch<I, D, ProtocolState> for Ignore {
    fn request(
        _: &mut ProtocolState,
        _: &Client,
        _: &I,
        _: I::Request,
        _: &D,
        _: &DisplayHandle,
        _: &mut DataInit<'_, ProtocolState>,
    ) {
    }
}

mod activation;
mod constraints;
mod decoration;
pub use axial_management::{Decorations, KeyboardConfig};
mod damage;
mod dmabuf;
mod drag;
#[cfg(axial_smithay)]
mod fixes;
mod foreign;
mod forward;
mod gestures;
mod idle;
mod ime;
mod keystate;
mod layer;
mod layout;
mod preview;
mod routing;
pub use routing::{ClientInfo, Project as SharedDevices, RouteChange};
mod screencopy;
mod shm;
mod surface;
mod syncobj;
mod text;
mod toplevel;
mod toplevel_list;
mod warp;
mod workspace;
mod xdg;
mod xwm;
use smithay::xwayland::XWaylandClientData;
pub use toplevel::Toplevel;
pub use xdg::{icon::ToplevelIcon, root_surface};

pub use dmabuf::DmabufContent;
pub use layer::accepts_layer_input;
use routing::Target;
pub use screencopy::{CapturePass, CaptureSource, CopyBatch, CursorImage};
pub use shm::{ShmContent, ShmFormat};
pub use surface::{BufferUpdate, FrameSurfaces, SurfaceCommit, surface_position};

use std::{
    collections::{HashMap, HashSet, VecDeque},
    error::Error,
    io,
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, atomic::AtomicUsize},
};

use smithay::{
    backend::input::{ButtonState, KeyState, Keycode},
    desktop::{PopupGrab, PopupManager},
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::{FilterResult, KeyboardHandle, XkbConfig, xkb},
        pointer::{
            AxisFrame, ButtonEvent, ClickGrab, CursorImageStatus, MotionEvent, PointerHandle,
            RelativeMotionEvent,
        },
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as KdeMode,
        wayland_server::{
            Client, DataInit, Dispatch, Display, DisplayHandle, ListeningSocket, Resource,
            backend::{
                ClientData, ClientId, DisconnectReason, GlobalId, InvalidId, ObjectId,
                protocol::ProtocolError,
            },
            protocol::{wl_output, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, SERIAL_COUNTER, Serial},
    wayland::{
        alpha_modifier::AlphaModifierState,
        compositor::{CompositorClientState, CompositorState},
        content_type::ContentTypeState,
        dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        foreign_toplevel_list::{ForeignToplevelHandle, ForeignToplevelListState},
        keyboard_shortcuts_inhibit::{
            KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState,
            KeyboardShortcutsInhibitor, KeyboardShortcutsInhibitorSeat,
        },
        output::OutputHandler,
        selection::{
            data_device::{DataDeviceState, set_data_device_focus},
            ext_data_control,
            primary_selection::{
                PrimarySelectionHandler, PrimarySelectionState, set_primary_focus,
            },
            wlr_data_control,
        },
        shell::{
            kde::decoration::KdeDecorationState,
            wlr_layer::WlrLayerShellState,
            xdg::{ToplevelSurface, XdgShellState, decoration::XdgDecorationState},
        },
        shm::ShmState,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OutputMode {
    pub width: u32,
    pub height: u32,
    pub refresh_millihz: u32,
    pub subpixel: Subpixel,
}

impl OutputMode {
    pub const fn new(width: u32, height: u32, refresh_millihz: u32) -> Self {
        Self {
            width,
            height,
            refresh_millihz,
            subpixel: Subpixel::Unknown,
        }
    }
}

fn xkb(config: &KeyboardConfig) -> Result<XkbConfig<'_>, Box<dyn Error>> {
    if config.repeat_rate < 0 || config.repeat_delay_ms < 0 {
        return Err("keyboard.repeat_rate and repeat_delay_ms must be nonnegative".into());
    }
    if [
        &config.layout,
        &config.variant,
        &config.model,
        &config.options,
    ]
    .into_iter()
    .any(|s| s.contains('\0'))
    {
        return Err("keyboard XKB fields cannot contain NUL".into());
    }
    Ok(XkbConfig {
        layout: &config.layout,
        variant: &config.variant,
        model: &config.model,
        options: Some(config.options.clone()),
        ..Default::default()
    })
}

pub fn check_keymap(config: &KeyboardConfig) -> Result<(), Box<dyn Error>> {
    keymap(config).map(drop)
}

fn keymap(config: &KeyboardConfig) -> Result<xkb::Keymap, Box<dyn Error>> {
    let cfg = xkb(config)?;
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::Keymap::new_from_names(
        &context,
        cfg.rules,
        cfg.model,
        cfg.layout,
        cfg.variant,
        cfg.options,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .ok_or_else(|| "failed to compile the configured XKB keymap".into())
}

const MAX_CLIENTS: usize = 256;
const MAX_CLIENTS_PER_DISPATCH: usize = 8;
const MAX_CALLBACKS_PER_CLIENT: usize = 64;
const MAX_PROTOCOL_OBJECTS_PER_CLIENT: usize = 4096;
const WL_DISPLAY_NO_MEMORY: u32 = 2;

pub enum WlEvent {
    ReloadSettings,
    LockChanged,
    SystemBell,
    ImportDmabuf(smithay::backend::allocator::dmabuf::Dmabuf, ImportNotifier),
    SurfaceCommitted(SurfaceCommit),
    SurfaceDestroyed(WlSurface),
    TreeChanged,
    ToplevelCreated(Toplevel),
    X11Ready,
    X11Stopped,
    X11Popup(WlSurface, Option<(WlSurface, [i64; 2])>),
    InitialConfigure(ToplevelSurface),
    ToplevelDestroyed(WlSurface),
    LayersChanged,
    Popup(xdg::Popup),
    ActivationRequested(String, WlSurface),
    CursorImageChanged(String, CursorImageStatus),
    DragRequest(String, WlSurface, u32, [f64; 2], Option<[i8; 2]>),
    ToplevelRequest(WlSurface, ToplevelRequest),
}

pub use axial_core::ToplevelRequest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientRole {
    Settings,
    Xwayland,
    Shell,
    Clipboard,
    SingleSeat,
}

#[derive(Default)]
struct ClientState {
    // Only accepted client sockets have a peer. Internal socketpairs belong to Axial.
    peer: Option<Result<OwnedFd, nix::errno::Errno>>,
    role: std::sync::OnceLock<ClientRole>,
    binding: Option<routing::Binding>,
    capture: std::sync::OnceLock<screencopy::Access>,
    compositor: CompositorClientState,
    surfaces: Arc<AtomicUsize>,
    pending_changes: Arc<()>,
}

impl ClientData for ClientState {
    fn disconnected(&self, client: ClientId, reason: DisconnectReason) {
        if let DisconnectReason::ProtocolError(error) = reason {
            eprintln!("axial: Wayland client {client:?} disconnected: {error}");
        }
    }
}

impl ClientState {
    fn get(client: &Client) -> Option<&Self> {
        client
            .get_data::<Self>()
            .or_else(|| client.get_data::<XWaylandClientData>()?.user_data().get())
    }

    fn compositor(client: &Client) -> &CompositorClientState {
        if let Some(x) = client.get_data::<XWaylandClientData>() {
            &x.compositor_state
        } else {
            &client
                .get_data::<Self>()
                .expect("registered client")
                .compositor
        }
    }
}

struct ProtocolState {
    x11: Option<xwm::Server>,
    lock: Option<surface::lock::Session>,
    idle: idle::Idle,
    keys: keystate::Keys,
    shortcuts: KeyboardShortcutsInhibitState,
    layout: layout::Layout,
    preview: preview::Preview,
    outputs: Vec<Output>,
    output_globals: Vec<Option<GlobalId>>,
    #[cfg(axial_smithay)]
    retired_outputs: fixes::Removals,
    #[cfg(not(axial_smithay))]
    retired_outputs: VecDeque<(std::time::Instant, GlobalId)>,
    desktop: workspace::Desktop,
    viewport_outputs: std::collections::BTreeMap<usize, (Output, GlobalId)>,
    copies: screencopy::Copies,
    display: DisplayHandle,
    compositor: CompositorState,
    shell: XdgShellState,
    icons: xdg::icon::Icons,
    last_bell: Option<std::time::Instant>,
    activation: smithay::wayland::xdg_activation::XdgActivationState,
    kde_decoration: KdeDecorationState,
    decorations: Decorations,
    layer_shell: WlrLayerShellState,
    shm: ShmState,
    sync: Option<syncobj::Sync>,
    dmabuf: DmabufState,
    dmabuf_global: Option<DmabufGlobal>,
    dmabuf_leases: dmabuf::DmabufLeases,
    data_device: DataDeviceState,
    drags: drag::Drags,
    primary_selection: PrimarySelectionState,
    ext_control: ext_data_control::DataControlState,
    wlr_control: wlr_data_control::DataControlState,
    foreign: foreign::Foreign,
    seats: SeatState<Self>,
    primary_seat: Seat<Self>,
    text: text::TextState,
    independent_seats: HashSet<Seat<Self>>,
    routes: HashMap<ClientId, routing::Route>,
    pointer_enters: HashMap<Seat<Self>, warp::Enter>,
    popups: PopupManager,
    popup_grabs: HashMap<Seat<Self>, PopupGrab<Self>>,
    layer_surfaces: HashMap<WlSurface, (Output, smithay::desktop::LayerSurface)>,
    events: VecDeque<WlEvent>,
    pending_callbacks: HashSet<WlSurface>,
    grants: HashMap<WlSurface, surface::Grant>,
    shm_leases: shm::ShmLeases,
    region_lengths: HashMap<ObjectId, usize>,
    region_rects: usize,
    surface_count: usize,
    surface_requests: usize,
    metadata_changed: bool,
    last_press: HashMap<Seat<Self>, activation::Press>,
    last_input: HashMap<Seat<Self>, (WlSurface, std::time::Instant)>,
    launch_hints: HashMap<Seat<Self>, std::time::Instant>,
    foreign_toplevel_list: ForeignToplevelListState,
    foreign_toplevel_handles: HashMap<ObjectId, toplevel_list::Mapped>,
    managers: Vec<toplevel_list::Manager>,
}

fn is_shell(client: &smithay::reexports::wayland_server::Client) -> bool {
    client
        .get_data::<ClientState>()
        .is_some_and(|s| s.role.get() == Some(&ClientRole::Shell))
}

fn can_control_clipboard(client: &smithay::reexports::wayland_server::Client) -> bool {
    client.get_data::<ClientState>().is_some_and(|s| {
        matches!(
            s.role.get(),
            Some(ClientRole::Shell | ClientRole::Clipboard)
        )
    })
}

impl ext_data_control::DataControlHandler for ProtocolState {
    // DMS 2.2.1 never destroys superseded PRIMARY offers. Keep normal clipboard
    // history available without letting text selection exhaust its connection.
    #[cfg(axial_smithay)]
    fn allow_primary_selection(&self, client: &Client) -> bool {
        client
            .get_credentials(&self.display)
            .ok()
            .and_then(|cred| std::fs::read_link(format!("/proc/{}/exe", cred.pid)).ok())
            .is_none_or(|exe| exe.file_name() != Some(std::ffi::OsStr::new("dms")))
    }

    fn data_control_state(&mut self) -> &mut ext_data_control::DataControlState {
        &mut self.ext_control
    }
}
impl wlr_data_control::DataControlHandler for ProtocolState {
    fn data_control_state(&mut self) -> &mut wlr_data_control::DataControlState {
        &mut self.wlr_control
    }
}

impl smithay::input::tablet::TabletSeatHandler for ProtocolState {
    type ToolFocus = WlSurface;
}

impl KeyboardShortcutsInhibitHandler for ProtocolState {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.shortcuts
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        inhibitor.activate();
    }
}
impl SeatHandler for ProtocolState {
    type KeyboardFocus = Target;
    type PointerFocus = Target;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&Target>) {
        self.last_press.remove(seat);
        self.preview.cancel_recording(seat);
        let client = focused
            .filter(|t| self.destination(&t.0, seat).is_some())
            .and_then(|t| t.0.client());
        if let Some(server) = &mut self.x11 {
            server.focus_selection(seat, client.as_ref() == Some(&server.client), &self.display);
        }
        set_data_device_focus(&self.display, seat, client.clone());
        set_primary_focus(&self.display, seat, client);
    }

    fn led_state_changed(&mut self, seat: &Seat<Self>, leds: smithay::input::keyboard::LedState) {
        if seat == &self.primary_seat {
            self.keys.changed(leds);
        }
    }

    #[cfg(axial_smithay)]
    fn cursor_seat(
        &self,
        client: &Client,
        wire: Seat<Self>,
        serial: Serial,
        allowed: bool,
    ) -> Option<Seat<Self>> {
        let Some(route) = self
            .routes
            .get(&client.id())
            .filter(|r| r.projects(routing::Project::Pointer))
        else {
            return allowed.then_some(wire);
        };
        // The forwarded enter did not replace the wire Seat's own focus or serial.
        (route.wire == wire && route.pointer_focus(self)?.serial == serial)
            .then(|| route.source.clone())
    }

    fn cursor_image(&mut self, seat: &Seat<Self>, image: CursorImageStatus) {
        self.events
            .push_back(WlEvent::CursorImageChanged(seat.name().into(), image));
    }
}

impl PrimarySelectionHandler for ProtocolState {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.primary_selection
    }
}

impl DmabufHandler for ProtocolState {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: smithay::backend::allocator::dmabuf::Dmabuf,
        notifier: ImportNotifier,
    ) {
        use smithay::backend::allocator::Buffer;
        let size = dmabuf.size();
        if size.w <= 0 || size.h <= 0 {
            notifier.invalid_dimensions();
            return;
        }
        if dmabuf.num_planes() != 1 {
            notifier.invalid_format();
            return;
        }
        self.events
            .push_back(WlEvent::ImportDmabuf(dmabuf, notifier));
    }
}

pub struct WaylandControl {
    x11_loop: Option<smithay::reexports::calloop::EventLoop<'static, ProtocolState>>,
    display: Display<ProtocolState>,
    state: ProtocolState,
    clients: VecDeque<ClientId>,
    inputs: Vec<Seat<ProtocolState>>,
    selected: usize,
    keyboard: KeyboardHandle<ProtocolState>,
    pointer: PointerHandle<ProtocolState>,
    frames: Vec<surface::Frames>,
    visible: HashMap<CaptureSource, FrameSurfaces>,
}

impl ProtocolState {
    #[cfg(axial_smithay)]
    fn retire_output(&mut self, global: GlobalId) {
        self.retired_outputs.retire(&self.display, global);
    }

    #[cfg(not(axial_smithay))]
    fn retire_output(&mut self, global: GlobalId) {
        // A client may have already sent wl_registry.bind before receiving
        // global_remove. Keep that bind valid while the notification travels.
        self.display.disable_global::<Self>(global.clone());
        self.retired_outputs.push_back((
            std::time::Instant::now() + std::time::Duration::from_secs(5),
            global,
        ));
    }
}

impl WaylandControl {
    pub fn display_handle(&self) -> DisplayHandle {
        self.display.handle()
    }

    pub fn dmabuf_imported(notifier: ImportNotifier) {
        if let Err(error) = notifier.successful::<ProtocolState>() {
            eprintln!("axial: DMA-BUF client disconnected during import: {error}");
        }
    }

    pub fn enable_dmabuf(
        &mut self,
        formats: &[(u32, u64)],
        device: Option<(u32, u32)>,
    ) -> Result<(), Box<dyn Error>> {
        if formats.is_empty() {
            return Ok(());
        }
        let formats = formats
            .iter()
            .map(|&(code, modifier)| smithay::backend::allocator::Format {
                code: code.try_into().expect("renderer advertised invalid fourcc"),
                modifier: modifier.into(),
            });
        let display = &self.state.display;
        let dmabuf = &mut self.state.dmabuf;
        self.state.dmabuf_global = Some(if let Some((major, minor)) = device {
            match syncobj::Sync::open(major, minor) {
                Ok(sync) => {
                    self.state.sync = Some(sync);
                    syncobj::register(display);
                }
                Err(e) => eprintln!("axial: explicit synchronization unavailable: {e}"),
            }
            let feedback =
                DmabufFeedbackBuilder::new(libc::makedev(major, minor), formats).build()?;
            dmabuf.create_global_with_default_feedback::<ProtocolState>(display, &feedback)
        } else {
            dmabuf.create_global::<ProtocolState>(display, formats)
        });
        Ok(())
    }

    pub fn new(
        name: &str,
        mode: OutputMode,
        config: &KeyboardConfig,
        decorations: Decorations,
        primary_name: &str,
    ) -> Result<Self, Box<dyn Error>> {
        let display = Display::<ProtocolState>::new()?;
        let handle = display.handle();
        let output = Self::make_output(name, mode, (0, 0))?;
        screencopy::desktop_outputs(&handle);
        workspace::register(&handle);
        foreign::register(&handle);
        drag::register(&handle);
        idle::register(&handle);
        text::register(&handle);
        keystate::register(&handle);
        warp::register(&handle);
        smithay::wayland::pointer_gestures::PointerGesturesState::new::<ProtocolState>(&handle);
        handle.create_global::<ProtocolState, toplevel_list::Manager, _>(1, ());
        let global = output.create_global::<ProtocolState>(&handle);

        #[cfg(axial_smithay)]
        let compositor = CompositorState::new_with_version::<ProtocolState>(&handle, 7);
        #[cfg(not(axial_smithay))]
        let compositor = CompositorState::new_v6::<ProtocolState>(&handle);
        #[cfg(axial_smithay)]
        handle.create_global::<ProtocolState, smithay::reexports::wayland_server::protocol::wl_fixes::WlFixes, _>(2, ());
        #[cfg(not(axial_smithay))]
        smithay::wayland::fixes::FixesState::new::<ProtocolState>(&handle);
        smithay::wayland::presentation::PresentationState::new::<ProtocolState>(
            &handle,
            libc::CLOCK_MONOTONIC as u32,
        );
        smithay::wayland::cursor_shape::CursorShapeManagerState::new::<ProtocolState>(&handle);
        smithay::wayland::relative_pointer::RelativePointerManagerState::new::<ProtocolState>(
            &handle,
        );
        smithay::wayland::pointer_constraints::PointerConstraintsState::new::<ProtocolState>(
            &handle,
        );
        AlphaModifierState::new::<ProtocolState>(&handle);
        ContentTypeState::new::<ProtocolState>(&handle);
        smithay::wayland::viewporter::ViewporterState::new::<ProtocolState>(&handle);
        let shell = XdgShellState::new_with_capabilities::<ProtocolState>(
            &handle,
            [
                xdg_toplevel::WmCapabilities::Maximize,
                xdg_toplevel::WmCapabilities::Fullscreen,
                xdg_toplevel::WmCapabilities::Minimize,
            ],
        );
        XdgDecorationState::new::<ProtocolState>(&handle);
        let kde_mode = match decorations {
            Decorations::None => KdeMode::None,
            Decorations::Client => KdeMode::Client,
        };
        let kde_decoration = KdeDecorationState::new::<ProtocolState>(&handle, kde_mode);
        let layer_shell = WlrLayerShellState::new::<ProtocolState>(&handle);
        let shm = ShmState::new::<ProtocolState>(&handle, vec![]);
        smithay::wayland::single_pixel_buffer::SinglePixelBufferState::new::<ProtocolState>(
            &handle,
        );
        let dmabuf = DmabufState::new();
        let data_device = DataDeviceState::new::<ProtocolState>(&handle);
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(&handle, primary_name);
        routing::register_single_seat(&handle, seat.global().expect("published seat"));
        ime::register(&handle);
        let keyboard =
            seat.add_keyboard(xkb(config)?, config.repeat_delay_ms, config.repeat_rate)?;
        let pointer = seat.add_pointer();
        let primary_selection = PrimarySelectionState::new::<ProtocolState>(&handle);
        let ext_control = ext_data_control::DataControlState::new::<ProtocolState, _>(
            &handle,
            Some(&primary_selection),
            can_control_clipboard,
        );
        let wlr_control = wlr_data_control::DataControlState::new::<ProtocolState, _>(
            &handle,
            Some(&primary_selection),
            can_control_clipboard,
        );
        xdg::icon::register(&handle);
        smithay::wayland::xdg_toplevel_tag::XdgToplevelTagManager::new::<ProtocolState>(&handle);
        smithay::wayland::shell::xdg::dialog::XdgDialogState::new::<ProtocolState>(&handle);
        surface::lock::register(&handle);
        let state = ProtocolState {
            x11: None,
            lock: None,
            idle: Default::default(),
            keys: Default::default(),
            shortcuts: KeyboardShortcutsInhibitState::new::<ProtocolState>(&handle),
            layout: Default::default(),
            preview: Default::default(),
            outputs: vec![output],
            output_globals: vec![Some(global)],
            retired_outputs: Default::default(),
            desktop: Default::default(),
            viewport_outputs: Default::default(),
            copies: Default::default(),
            display: handle.clone(),
            compositor,
            shell,
            icons: Default::default(),
            drags: Default::default(),
            last_bell: None,
            activation: smithay::wayland::xdg_activation::XdgActivationState::new::<ProtocolState>(
                &handle,
            ),
            kde_decoration,
            decorations,
            layer_shell,
            shm,
            dmabuf,
            sync: None,
            dmabuf_global: None,
            dmabuf_leases: Default::default(),
            data_device,
            primary_selection,
            ext_control,
            wlr_control,
            foreign: Default::default(),
            seats,
            primary_seat: seat.clone(),
            text: Default::default(),
            independent_seats: HashSet::new(),
            routes: HashMap::new(),
            pointer_enters: HashMap::new(),
            popups: PopupManager::default(),
            popup_grabs: HashMap::new(),
            layer_surfaces: HashMap::new(),
            events: VecDeque::new(),
            pending_callbacks: HashSet::new(),
            grants: HashMap::new(),
            shm_leases: Default::default(),
            surface_requests: 0,
            metadata_changed: false,
            last_press: HashMap::new(),
            last_input: HashMap::new(),
            launch_hints: HashMap::new(),
            foreign_toplevel_list: ForeignToplevelListState::new::<ProtocolState>(&handle),
            foreign_toplevel_handles: HashMap::new(),
            managers: Vec::new(),
            region_lengths: HashMap::new(),
            region_rects: 0,
            surface_count: 0,
        };
        Ok(Self {
            x11_loop: None,
            display,
            state,
            clients: VecDeque::new(),
            inputs: vec![seat],
            selected: 0,
            keyboard,
            pointer,
            frames: vec![Default::default()],
            visible: HashMap::new(),
        })
    }

    fn make_output(
        name: &str,
        mode: OutputMode,
        position: (i32, i32),
    ) -> Result<Output, Box<dyn Error>> {
        let width: i32 = mode.width.try_into()?;
        let height: i32 = mode.height.try_into()?;
        let refresh: i32 = mode.refresh_millihz.try_into()?;
        if width <= 0 || height <= 0 || refresh <= 0 {
            return Err("Wayland output mode must be positive".into());
        }
        let output = Output::new(
            name.to_owned(),
            PhysicalProperties {
                serial_number: String::new(),
                size: (0, 0).into(),
                subpixel: mode.subpixel,
                make: "Axial".into(),
                model: name.to_owned(),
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
            Some(position.into()),
        );
        Ok(output)
    }

    pub fn primary_output_name(&self) -> String {
        self.state.outputs[0].name()
    }

    pub fn add_output(&mut self, name: &str, mode: OutputMode) -> Result<usize, Box<dyn Error>> {
        self.state.cancel_preview();
        let index = self.state.outputs.len();
        let position = if let Some(pos) = self.state.layout.position(name) {
            pos
        } else {
            let x = self
                .state
                .outputs
                .iter()
                .zip(&self.state.output_globals)
                .filter(|(_, g)| g.is_some())
                .map(|(o, _)| {
                    i64::from(o.current_location().x) + i64::from(layout::logical_size(o).w)
                })
                .max()
                .unwrap_or(0);
            (x.try_into()?, 0)
        };
        let output = Self::make_output(name, mode, position)?;
        output.change_current_state(None, Some(self.initial_transform(name)), None, None);
        let global = output.create_global::<ProtocolState>(&self.state.display);
        self.state
            .copies
            .publish(&self.state.display, CaptureSource::Physical(index), &output);
        self.state.output_globals.push(Some(global));
        self.state.outputs.push(output);
        self.state.layout_changed(index);
        self.frames.push(Default::default());
        Ok(index)
    }

    pub fn disconnect_output(&mut self, index: usize) {
        self.state.cancel_preview();
        if let Some(lock) = &mut self.state.lock {
            lock.disconnect(index);
        }
        self.leave_output(
            CaptureSource::Physical(index),
            &self.state.outputs[index].clone(),
        );
        let state = &mut self.state;
        state.stop_source(CaptureSource::Physical(index));
        state.workspace_leave_output(&state.outputs[index]);
        let global = state.output_globals[index]
            .take()
            .expect("output global is registered before removal");
        state.retire_output(global);
        state.close_layers(&state.outputs[index].clone());
        state.layout_changed(index);
    }

    pub fn reconnect_output(
        &mut self,
        index: usize,
        mode: OutputMode,
    ) -> Result<(), Box<dyn Error>> {
        self.state.cancel_preview();
        let state = &mut self.state;
        let output = Self::make_output(
            &state.outputs[index].name(),
            mode,
            state.outputs[index].current_location().into(),
        )?;
        output.change_current_state(
            None,
            Some(state.outputs[index].current_transform()),
            None,
            None,
        );
        state.output_globals[index] = Some(output.create_global::<ProtocolState>(&state.display));
        state
            .copies
            .publish(&state.display, CaptureSource::Physical(index), &output);
        state.outputs[index] = output;
        state.layout_changed(index);
        Ok(())
    }

    pub fn add_seat(
        &mut self,
        name: &str,
        config: &KeyboardConfig,
    ) -> Result<usize, Box<dyn Error>> {
        let mut seat = self.state.seats.new_wl_seat(&self.state.display, name);
        seat.add_keyboard(xkb(config)?, config.repeat_delay_ms, config.repeat_rate)?;
        seat.add_pointer();
        self.inputs.push(seat);
        Ok(self.inputs.len() - 1)
    }

    pub fn publish_viewport(&mut self, index: usize, name: &str, [w, h]: [u32; 2]) {
        let refresh = self.state.outputs[0]
            .current_mode()
            .expect("output has a current mode")
            .refresh;
        let size = (
            i32::try_from(w).expect("viewport width fits the output coordinate range"),
            i32::try_from(h).expect("viewport height fits the output coordinate range"),
        );
        let output = Output::new(
            format!("Axial-view-{name}"),
            PhysicalProperties {
                serial_number: String::new(),
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Axial".into(),
                model: format!("Viewport {name}"),
            },
        );
        let mode = Mode {
            size: size.into(),
            refresh,
        };
        output.set_preferred(mode);
        output.change_current_state(
            Some(mode),
            Some(smithay::utils::Transform::Normal),
            Some(Scale::Integer(1)),
            Some((0, 0).into()),
        );
        let global = output.create_global::<ProtocolState>(&self.state.display);
        self.state
            .copies
            .publish(&self.state.display, CaptureSource::Virtual(index), &output);
        self.state.viewport_outputs.insert(index, (output, global));
        self.state.desktop_changed();
    }

    pub fn unpublish_viewport(&mut self, index: usize) {
        if let Some((output, global)) = self.state.viewport_outputs.remove(&index) {
            self.leave_output(CaptureSource::Virtual(index), &output);
            self.state.workspace_leave_output(&output);
            self.state.close_layers(&output);
            self.state.retire_output(global);
            self.state.desktop_changed();
        }
        self.state.stop_source(CaptureSource::Virtual(index));
    }

    pub fn update_keyboards(
        &mut self,
        old: &KeyboardConfig,
        next: &KeyboardConfig,
    ) -> Result<(), Box<dyn Error>> {
        let keyboards = || {
            self.inputs
                .iter()
                .map(|seat| seat.get_keyboard().expect("seat provides a keyboard"))
        };
        let mut map = old.clone();
        map.repeat_rate = next.repeat_rate;
        map.repeat_delay_ms = next.repeat_delay_ms;
        if map != *next {
            // Freeze the compiled keymap before updating any Seat.
            let text = keymap(next)?.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
            for (i, keyboard) in keyboards().enumerate() {
                if let Err(error) = keyboard.set_keymap_from_string(&mut self.state, text.clone()) {
                    for previous in keyboards().take(i) {
                        previous.set_xkb_config(&mut self.state, xkb(old)?)?;
                    }
                    return Err(error.into());
                }
            }
        }
        if old.repeat_rate != next.repeat_rate || old.repeat_delay_ms != next.repeat_delay_ms {
            for keyboard in keyboards() {
                keyboard.change_repeat_info(next.repeat_rate, next.repeat_delay_ms);
            }
        }
        Ok(())
    }

    pub fn selected_seat(&self) -> usize {
        self.selected
    }

    pub fn select_seat(&mut self, index: usize) {
        let seat = &self.inputs[index];
        self.selected = index;
        self.pointer = seat.get_pointer().expect("seat provides a pointer");
        self.keyboard = seat.get_keyboard().expect("seat provides a keyboard");
    }

    fn record_press(&mut self, serial: Serial, focus: Option<WlSurface>) {
        let seat = &self.inputs[self.selected];
        self.state.launch_hints.remove(seat);
        if let Some(surface) = focus.filter(|s| self.state.destination(s, seat).is_some()) {
            let at = std::time::Instant::now();
            if self.state.layer_surfaces.contains_key(&surface)
                && surface.client().as_ref().is_some_and(is_shell)
            {
                self.state.launch_hints.insert(seat.clone(), at);
            }
            // A focus change invalidates the serial, but not the origin of
            // an application launch or a popup triggered by this press.
            self.state
                .last_input
                .insert(seat.clone(), (surface.clone(), at));
            self.state.last_press.insert(
                seat.clone(),
                activation::Press {
                    serial,
                    button_release: None,
                    key_release: None,
                    focus: surface,
                    at,
                    issued: false,
                },
            );
        } else {
            self.state.last_press.remove(seat);
        }
    }

    pub fn event_fd(&self) -> io::Result<OwnedFd> {
        self.display.as_fd().try_clone_to_owned()
    }

    pub fn accept(
        &mut self,
        socket: &ListeningSocket,
        role: impl Fn(u32) -> Option<ClientRole>,
    ) -> io::Result<()> {
        for _ in 0..MAX_CLIENTS_PER_DISPATCH {
            let Some(stream) = socket.accept()? else {
                break;
            };
            if self.clients.len() < MAX_CLIENTS {
                // Bind the process identity to this connection. A numeric PID may be
                // reused long before the user asks to terminate the client.
                let data = ClientState {
                    peer: Some(nix::sys::socket::getsockopt(
                        &stream,
                        nix::sys::socket::sockopt::PeerPidfd,
                    )),
                    ..Default::default()
                };
                let client = self.state.display.insert_client(stream, Arc::new(data))?;
                if let Ok(cred) = client.get_credentials(&self.state.display) {
                    let pid = cred.pid as u32;
                    if let Some(role) = role(pid) {
                        client
                            .get_data::<ClientState>()
                            .expect("client has initialized protocol state")
                            .role
                            .set(role)
                            .expect("assign client role once");
                    }
                    if self.state.copies.portal {
                        screencopy::identify(&client, pid);
                    }
                }
                self.clients.push_back(client.id());
            }
        }
        Ok(())
    }

    /// Release retired globals even if no Wayland client sends another request.
    #[cfg(axial_smithay)]
    pub fn expire_outputs(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        // Retiring a global can disconnect a client outside request dispatch.
        // Run the destructors even when no more socket events are forthcoming.
        if !self.state.retired_outputs.dead.is_empty() {
            let dead = std::mem::take(&mut self.state.retired_outputs.dead);
            self.clients.retain(|client| !dead.contains(client));
            for client in dead {
                self.finish_disconnect(client);
            }
            if !self.state.events.is_empty() {
                return Some(now);
            }
        }
        self.state.retired_outputs.expire(&self.state.display, now)
    }

    #[cfg(not(axial_smithay))]
    pub fn expire_outputs(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        while let Some((_, global)) = self
            .state
            .retired_outputs
            .pop_front_if(|(deadline, _)| *deadline <= now)
        {
            self.state.display.remove_global::<ProtocolState>(global);
        }
        self.state.retired_outputs.front().map(|&(at, _)| at)
    }

    pub fn dispatch(&mut self) -> io::Result<()> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};

        let mut idle = 0;
        for _ in 0..self.clients.len().min(MAX_CLIENTS_PER_DISPATCH) {
            let client = self
                .clients
                .pop_front()
                .expect("dispatch queue contains the selected client");
            self.state.surface_requests = 0;
            match self
                .display
                .backend()
                .dispatch_single_client(&mut self.state, client.clone())
            {
                Ok(count) => {
                    if count > 0 {
                        self.refresh_route(&client);
                    }
                    let Ok((objects, callbacks)) = self.object_counts(client.clone()) else {
                        self.forget_client(&client);
                        continue;
                    };
                    if objects > MAX_PROTOCOL_OBJECTS_PER_CLIENT
                        || callbacks > MAX_CALLBACKS_PER_CLIENT
                    {
                        self.reject_resources(client, objects, callbacks);
                        continue;
                    }
                    // Stop probing idle sockets once the display is drained. Keep
                    // recent senders at the front only when nobody else is ready.
                    if !self.clients.is_empty() {
                        let mut display = [PollFd::new(&self.display, PollFlags::IN)];
                        if rustix::io::retry_on_intr(|| {
                            poll(&mut display, Some(&Timespec::default()))
                        })? == 0
                        {
                            self.clients.rotate_right(idle);
                            self.clients.push_front(client);
                            break;
                        }
                    }
                    idle = 0;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => idle += 1,
                // The backend closes and cleans up a disconnected or invalid client.
                Err(_) => {
                    self.forget_client(&client);
                    continue;
                }
            }
            self.clients.push_back(client);
        }
        Ok(())
    }

    // Server-created objects (e.g. selection offers) can grow between requests.
    // Count both ID spaces at the object map, independently of request volume.
    #[cfg(axial_smithay)]
    fn object_counts(&mut self, client: ClientId) -> Result<(usize, usize), InvalidId> {
        self.display.backend().object_counts(client)
    }

    #[cfg(not(axial_smithay))]
    fn object_counts(&mut self, client: ClientId) -> Result<(usize, usize), InvalidId> {
        let mut objects = 0;
        let mut callbacks = 0;
        self.state
            .display
            .backend_handle()
            .with_all_objects_for(client, |object| {
                objects += 1;
                callbacks += usize::from(object.interface().name == "wl_callback");
            })?;
        Ok((objects, callbacks))
    }

    fn reject_resources(&mut self, client: ClientId, objects: usize, callbacks: usize) {
        let handle = self.state.display.backend_handle();
        let mut display = None;
        let mut counts = HashMap::new();
        handle
            .with_all_objects_for(client.clone(), |object| {
                *counts.entry(object.interface().name).or_insert(0usize) += 1;
                if object.protocol_id() == 1 {
                    display = Some(object);
                }
            })
            .expect("live client after checking its object count");
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_unstable_by_key(|&(name, count)| (std::cmp::Reverse(count), name));
        // Xwayland inherits a socketpair created by Axial, so peer credentials
        // alone would incorrectly identify the compositor as the offending app.
        let xwayland = self
            .state
            .x11
            .as_ref()
            .is_some_and(|x| x.client.id() == client);
        let pid = handle
            .get_client_credentials(client.clone())
            .expect("live client")
            .pid;
        let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
            .unwrap_or_else(|error| format!("<{error}>").into());
        eprintln!(
            "axial: Wayland client {client:?} pid={pid} exe={exe:?} xwayland={xwayland} objects={objects} wl_callback={callbacks} interfaces={counts:?}"
        );
        let reason = if callbacks > MAX_CALLBACKS_PER_CLIENT {
            format!("wl_callback {callbacks} > {MAX_CALLBACKS_PER_CLIENT}")
        } else {
            format!("objects {objects} > {MAX_PROTOCOL_OBJECTS_PER_CLIENT}")
        };
        handle.post_error(
            display.expect("every connection has wl_display@1"),
            WL_DISPLAY_NO_MEMORY,
            std::ffi::CString::new(format!("Wayland resource limit exceeded: {reason}"))
                .expect("resource counts contain no NUL"),
        );
        self.finish_disconnect(client);
    }

    pub fn reject(&mut self, surface: &WlSurface, message: &str) {
        if let Some(client) = surface.client() {
            let id = client.id();
            self.disconnect(id, no_memory(message));
        }
    }

    pub fn disconnect_client(
        &mut self,
        surface: &WlSurface,
        kill: bool,
    ) -> Result<(), Box<dyn Error>> {
        let client = surface.client().ok_or("Window closed")?;
        let state = ClientState::get(&client).ok_or("Unknown client")?;
        if state.role.get() == Some(&ClientRole::Xwayland) {
            return Err("Cannot disconnect the shared Xwayland server".into());
        }
        let peer = state
            .peer
            .as_ref()
            .ok_or("Cannot disconnect an internal connection")?;
        let pidfd = if kill {
            let credentials = client.get_credentials(&self.state.display)?;
            if credentials.pid <= 1 || credentials.pid as u32 == std::process::id() {
                return Err("Cannot terminate the compositor or system process".into());
            }
            Some(
                peer.as_ref()
                    .map_err(|e| format!("Cannot identify client process: {e}"))?,
            )
        } else {
            None
        };
        self.disconnect(client.id(), DisconnectReason::ConnectionClosed);
        if let Some(fd) = pidfd {
            use rustix::process::{Signal, pidfd_send_signal};
            // Closing the connection may already have caused the process to exit.
            if let Err(e) = pidfd_send_signal(fd, Signal::KILL)
                && e != rustix::io::Errno::SRCH
            {
                return Err(format!("Disconnected, but could not kill the process: {e}").into());
            }
        }
        Ok(())
    }

    fn disconnect(&mut self, client: ClientId, reason: DisconnectReason) {
        self.clients.retain(|c| c != &client);
        self.state
            .display
            .backend_handle()
            .kill_client(client.clone(), reason);
        self.finish_disconnect(client);
    }

    fn forget_client(&mut self, client: &ClientId) {
        self.state.routes.remove(client);
        #[cfg(axial_smithay)]
        self.state
            .retired_outputs
            .disconnected(&self.state.display, client);
    }

    fn finish_disconnect(&mut self, client: ClientId) {
        // Outside request dispatch, the backend only marks the connection dead.
        // Run the backend destructors now, even if the peer never writes again.
        let _ = self
            .display
            .backend()
            .dispatch_single_client(&mut self.state, client.clone());
        self.forget_client(&client);
    }

    pub fn take_metadata_change(&mut self) -> bool {
        std::mem::take(&mut self.state.metadata_changed)
    }

    pub fn next_event(&mut self) -> Option<WlEvent> {
        self.state.events.pop_front()
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.display.flush_clients()
    }

    pub fn focus(&mut self, surface: Option<WlSurface>) {
        if surface
            .as_ref()
            .is_some_and(|s| !accepts_layer_input(s, self.selected))
        {
            return;
        }
        self.keyboard.set_focus(
            &mut self.state,
            surface.map(Target),
            SERIAL_COUNTER.next_serial(),
        );
    }

    pub fn keyboard_focus_for(&self, index: usize) -> Option<WlSurface> {
        self.inputs[index]
            .get_keyboard()
            .expect("seat provides a keyboard")
            .current_focus()
            .map(|t| t.0)
    }

    pub fn focused_elsewhere(&self, surface: &WlSurface) -> bool {
        (0..self.inputs.len())
            .any(|i| i != self.selected && self.keyboard_focus_for(i).as_ref() == Some(surface))
    }

    pub fn shortcuts_inhibited(&self) -> bool {
        self.keyboard_focus()
            .and_then(|surface| {
                self.inputs[self.selected].keyboard_shortcuts_inhibitor_for_surface(&surface)
            })
            .is_some_and(|inhibitor| inhibitor.is_active())
    }

    pub fn keyboard_focus(&self) -> Option<WlSurface> {
        self.keyboard.current_focus().map(|t| t.0)
    }

    fn forward_key(&mut self, key: Keycode, key_state: KeyState, time: u32) {
        let serial = SERIAL_COUNTER.next_serial();
        self.keyboard
            .input(&mut self.state, key, key_state, serial, time, |_, _, _| {
                FilterResult::<()>::Forward
            });
        if key_state == KeyState::Pressed {
            self.record_press(serial, self.keyboard_focus());
        }
    }

    fn implicit_grab(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.pointer
            .with_grab(|_, grab| {
                if grab.is::<ClickGrab<ProtocolState>>() {
                    grab.start_data().focus.clone().map(|(t, p)| (t.0, p))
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
        relative: Option<&RelativeMotionEvent>,
    ) {
        let mut location = Point::<f64, Logical>::from((position[0], position[1]));
        // A muted hover must not become a cached enter. On handoff or
        // detach the next hit must produce wl_pointer.enter before button.
        let focus = target
            .filter(|(surface, _)| {
                self.state
                    .destination(surface, &self.inputs[self.selected])
                    .is_some()
            })
            .map(|(surface, [x, y])| {
                let local = Point::from((x, y));
                // ClickGrab reuses its original focus offset, even after a scale
                // or placement change. Preserve the surface-local coordinates.
                if let Some((grab, origin)) = self.implicit_grab()
                    && surface == grab
                {
                    location = origin + local;
                }
                (Target(surface), location - local)
            });
        // Enter already gives the destination position. Only motion within
        // the same surface has a delta relative to its previous position.
        let relative = relative.filter(|_| {
            self.pointer.current_focus().as_ref() == focus.as_ref().map(|(target, _)| target)
        });
        self.pointer.motion(
            &mut self.state,
            focus,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        if let Some(event) = relative {
            self.pointer_relative_motion(event);
        } else {
            self.pointer.frame(&mut self.state);
        }
    }

    pub fn pointer_relative_motion(&mut self, event: &RelativeMotionEvent) {
        let focus = self
            .pointer
            .current_focus()
            .map(|surface| (surface, self.pointer.current_location()));
        self.pointer.relative_motion(&mut self.state, focus, event);
        self.pointer.frame(&mut self.state);
    }

    pub fn pointer_button(&mut self, button: u32, pressed: bool, time: u32) {
        let serial = SERIAL_COUNTER.next_serial();
        let recipient = self.pointer_focus();
        self.pointer.button(
            &mut self.state,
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
        self.pointer.frame(&mut self.state);
        if pressed {
            self.record_press(serial, recipient);
        } else if let Some(press) = self.state.last_press.get_mut(&self.inputs[self.selected])
            && recipient.as_ref() == Some(&press.focus)
        {
            // Some menus open on button release. Keep the press serial valid too.
            press.button_release = Some(serial);
        }
    }

    pub fn pointer_axis(&mut self, frame: AxisFrame) {
        self.pointer.axis(&mut self.state, frame);
        self.pointer.frame(&mut self.state);
    }

    pub fn pointer_is_grabbed(&self) -> bool {
        self.pointer.is_grabbed()
    }

    pub fn pointer_focus(&self) -> Option<WlSurface> {
        self.pointer.current_focus().map(|t| t.0)
    }
}

// Inside a request handler, the backend performs cleanup as it returns from dispatch.
fn reject(resource: &impl Resource, message: &str) {
    if let Some(handle) = resource.handle().upgrade()
        && let Ok(client) = handle.get_client(resource.id())
    {
        handle.kill_client(client, no_memory(message));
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

#[cfg(test)]
impl WaylandControl {
    fn for_test() -> Result<Self, Box<dyn Error>> {
        Self::new(
            "test",
            OutputMode::new(100, 80, 60000),
            &Default::default(),
            Default::default(),
            "seat0",
        )
    }
}

#[test]
fn outputs_expire_without_client_traffic() -> Result<(), Box<dyn Error>> {
    let mut wl = WaylandControl::for_test()?;
    wl.publish_viewport(1, "scratch", [100, 80]);
    let output = wl.state.viewport_outputs[&1].1.clone();
    let handle = wl.display_handle().backend_handle();
    let before = std::time::Instant::now();
    wl.unpublish_viewport(1);
    #[cfg(axial_smithay)]
    assert_eq!(wl.expire_outputs(before), None);
    #[cfg(not(axial_smithay))]
    {
        let deadline = wl.expire_outputs(before).expect("bind grace period");
        assert!(deadline >= before + std::time::Duration::from_secs(5));
        assert!(handle.global_info(output.clone())?.disabled);
        assert_eq!(
            wl.expire_outputs(deadline + std::time::Duration::from_secs(1)),
            None
        );
    }
    assert!(handle.global_info(output).is_err());
    Ok(())
}

#[test]
fn server_objects_between_requests_count_towards_the_connection_limit() -> Result<(), Box<dyn Error>>
{
    use smithay::reexports::{
        wayland_protocols::ext::workspace::v1::server::ext_workspace_handle_v1::ExtWorkspaceHandleV1,
        wayland_server::protocol::wl_callback::WlCallback,
    };
    use std::os::unix::net::UnixStream;

    struct Peer;
    wayland_client::delegate_noop!(Peer: ignore wayland_client::protocol::wl_callback::WlCallback);

    let mut wl = WaylandControl::for_test()?;
    let (server, peer) = UnixStream::pair()?;
    let mut display = wl.display_handle();
    let client = display.insert_client(server, Arc::new(ClientState::default()))?;
    wl.clients.push_back(client.id());
    let conn = wayland_client::Connection::from_socket(peer)?;
    let queue = conn.new_event_queue::<Peer>();
    let sync = || {
        conn.display().sync(&queue.handle(), ());
        conn.flush()
    };

    // Retiring a callback frees its ID for a different interface.
    let callback = client.create_resource::<WlCallback, _, ProtocolState>(
        &display,
        1,
        smithay::wayland::GlobalData,
    )?;
    assert_eq!(wl.object_counts(client.id())?, (2, 1));
    display
        .backend_handle()
        .destroy_object::<ProtocolState>(&callback.id())?;

    // Simulate server allocations while the peer is idle. The display counts
    // toward the limit, but the transient wl_display.sync callback is gone
    // by the time dispatch returns.
    let allocate =
        || client.create_resource::<ExtWorkspaceHandleV1, _, ProtocolState>(&display, 1, ());
    for _ in 1..MAX_PROTOCOL_OBJECTS_PER_CLIENT {
        allocate()?;
    }
    sync()?;
    wl.dispatch()?;
    assert_eq!(
        wl.object_counts(client.id())?,
        (MAX_PROTOCOL_OBJECTS_PER_CLIENT, 0)
    );

    allocate()?;
    sync()?;
    wl.dispatch()?;
    assert!(wl.object_counts(client.id()).is_err());
    use wayland_client::backend::WaylandError;
    match conn
        .prepare_read()
        .expect("single reader")
        .read()
        .expect_err("peer rejected")
    {
        // libwayland translates WL_DISPLAY_ERROR_NO_MEMORY to ENOMEM.
        WaylandError::Io(e) => assert_eq!(e.raw_os_error(), Some(libc::ENOMEM)),
        WaylandError::Protocol(error) => {
            assert_eq!(error.code, WL_DISPLAY_NO_MEMORY);
            assert!(error.message.contains("objects 4097 > 4096"));
        }
    }
    Ok(())
}
