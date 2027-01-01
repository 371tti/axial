//! Opt-in local endpoints. One connection and one outstanding request per seat.
//! Socket reads and slow consumers never block Wayland or the renderer.
use crate::desktop::{Damage, ViewStyle, ViewportIcon};
use std::{collections::HashSet, os::unix::fs::MetadataExt, sync::mpsc, time::Duration};

use axial_management::control::{self, CameraCommand, ViewportInfo, valid_name};
use axial_renderer::TextureRef;
use axial_wl::{CaptureSource, RouteChange};
use calloop::{EventLoop, Interest, Mode, PostAction, channel, generic::Generic};
use smithay::{
    backend::input::{Axis, AxisSource, KeyState},
    input::pointer::{AxisFrame, CursorImageStatus, RelativeMotionEvent},
    reexports::wayland_server::ListeningSocket,
    utils::{Clock, Monotonic},
};
use std::os::fd::OwnedFd;

use super::{KeyboardConfig, Runtime, WindowManager, WlSurface};
use crate::Result;
use axial_config::PhysicalSeat;
use axial_core::{Event, WindowId};

mod pointers;
mod socket;

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Observe,
    Control,
}

enum Request {
    Views(ViewRequest, Answer),
    Seat(usize, Command, Answer),
    Disconnect(usize, Access),
}

enum ViewRequest {
    List,
    Mcp,
    Current,
    Open(String),
    Create(String, [u32; 2], ViewportIcon),
}

struct Command {
    target: Option<(usize, u64)>,
    action: Action,
}

enum Action {
    Claim(String),
    Capture(Option<String>),
    List,
    Create(String),
    Destroy(String),
    Assign(Option<String>),
    Info,
    Viewports,
    Windows,
    Wmc(String),
    Camera(CameraCommand),
    Input(SeatInput),
}

enum SeatInput {
    Text(String),
    Move([f64; 2]),
    Motion([f64; 2]),
    Key(u32, bool),
    Button(u32, bool),
    Scroll([i32; 2]),
}

enum Reply {
    Error(String),
    Done,
    Claimed(String),
    Created(usize),
    List(Vec<String>),
    Info {
        size: [u32; 2],
        pointer: [f64; 2],
        origin: [i64; 2],
        scale: f64,
        focus: u64,
    },
    Viewports(Vec<ViewportInfo>),
    Windows(control::Windows),
    Wmc(axial_management::Plan),
    Mcp(OwnedFd),
    View {
        fd: OwnedFd,
        id: usize,
        output: String,
        size: [u32; 2],
        generation: u64,
        name: String,
    },
    Frame {
        size: [u32; 2],
        frame_id: u64,
        pixels: Vec<u8>,
    },
}
type Answer = mpsc::Sender<Reply>;

fn respond(answer: Answer, result: Result<Reply>) -> Result<()> {
    let reply = match result {
        Ok(reply) => reply,
        Err(e) if axial_renderer::is_device_lost(e.as_ref()) => return Err(e),
        Err(e) => Reply::Error(e.to_string()),
    };
    let _ = answer.send(reply);
    Ok(())
}

struct Agent {
    // wl_seat.name is immutable. Axial labels may change independently.
    name: String,
    connected: bool,
    owner: Option<String>,
    viewport: Option<usize>,
    pointer: [f64; 2],
    cursor: CursorImageStatus,
    tag: Option<TextureRef>,
}

// The greeter has one physical Seat. Claiming the pool connection does not
// displace local input until RD attaches to the live capture it opened.
#[derive(Default)]
pub(super) enum GreeterSeat {
    #[default]
    Available,
    Local,
    Claimed,
    Attached {
        target: (usize, u64),
        used: bool,
    },
}

enum LoginRequest {
    Claim,
    Attach,
    Input(SeatInput),
}

impl GreeterSeat {
    // An RD permit can be released before the event loop sees Disconnect.
    // Never give a second connection a capture of the previous login attempt.
    pub(super) fn can_open(&self) -> bool {
        matches!(self, Self::Available)
    }

    // Only the UI knows whether a credential is still in its fields.
    // A probe with no input may return the same UI to the console.
    pub(super) fn disconnect_requires_restart(&mut self) -> bool {
        match self {
            Self::Attached { used: true, .. } => true,
            Self::Local => false,
            _ => {
                *self = Self::Available;
                false
            }
        }
    }

    fn authorize(
        &mut self,
        command: Command,
        active: (usize, u64),
        name: &str,
        idle: impl FnOnce() -> bool,
    ) -> Result<LoginRequest> {
        if self.can_open() && matches!(command.action, Action::Claim(_)) {
            *self = Self::Claimed;
            return Ok(LoginRequest::Claim);
        }
        if command.target != Some(active) {
            return Err("expected the active greeter viewport and generation".into());
        }
        match (&mut *self, command.action) {
            (Self::Claimed, Action::Assign(Some(view))) if view == name => {
                if !idle() {
                    return Err("greeter input is busy".into());
                }
                *self = Self::Attached {
                    target: active,
                    used: false,
                };
                Ok(LoginRequest::Attach)
            }
            (Self::Attached { target, used }, Action::Input(input))
                if *target == active && !matches!(input, SeatInput::Move(_)) =>
            {
                *used = true;
                Ok(LoginRequest::Input(input))
            }
            _ => Err("command unavailable on the greeter".into()),
        }
    }
}

// One outstanding reply per connection. A lock cancels queued and submitted
// captures together. The image size is fixed only when rendering starts.
struct Capture {
    source: CaptureSource,
    answer: Answer,
    submitted: Option<[u32; 2]>,
}

#[derive(Default)]
pub(super) struct Controls {
    mcp_enabled: bool,
    // One pipe per enabled period. Closing the only writer revokes all
    // outstanding MCP sessions, including read-only captures with no seat.
    mcp_sessions: Option<(OwnedFd, OwnedFd)>,
    seats: Vec<Agent>,
    local_count: usize,
    pool_start: Option<usize>,
    temporary: HashSet<usize>,
    captures: Vec<Capture>,
}

impl Controls {
    // Keep the same wl_seat (including its focus) across reorder and rename.
    // Only idle pool slots can extend the startup set of physical seats.
    pub(super) fn physical_plan(
        &self,
        seats: &[PhysicalSeat],
    ) -> Result<Option<Vec<(usize, PhysicalSeat)>>> {
        let mut free = Vec::new();
        for (i, slot) in self.seats.iter().enumerate().skip(1) {
            if i < self.local_count
                || (self.pool_start.is_some_and(|start| i >= start) && !slot.connected)
            {
                free.push(i);
            } else if seats
                .iter()
                .any(|s| s.name == slot.name || Some(&s.name) == slot.owner.as_ref())
            {
                return Err(format!(
                    "Seat name is in use: {}",
                    slot.owner.as_ref().unwrap_or(&slot.name)
                )
                .into());
            }
        }
        if free.len() < seats.len() - 1 {
            return Ok(None);
        }
        let mut slots = vec![None; seats.len()];
        slots[0] = Some(0);
        for (slot, seat) in slots.iter_mut().zip(seats).skip(1) {
            if let Some(pos) = free
                .iter()
                .position(|&i| self.seats[i].owner.as_ref() == Some(&seat.name))
            {
                *slot = Some(free.remove(pos));
            }
        }
        // Reuse a renamed active seat before taking another idle slot.
        free.sort_by_key(|&i| self.seats[i].owner.is_none());
        let mut free = free.into_iter();
        Ok(Some(
            slots
                .into_iter()
                .zip(seats.iter().cloned())
                .map(|(slot, seat)| {
                    (
                        slot.unwrap_or_else(|| {
                            free.next().expect(
                                "Physical seat assignment exhausted slots after the capacity check",
                            )
                        }),
                        seat,
                    )
                })
                .collect(),
        ))
    }

    pub(super) fn set_mcp(&mut self, enabled: bool) {
        self.mcp_enabled = enabled;
        if !enabled {
            self.mcp_sessions = None;
        }
    }

    fn mcp_session(&mut self) -> Result<OwnedFd> {
        if !self.mcp_enabled {
            return Err("MCP is disabled".into());
        }
        let (reader, _) = match &mut self.mcp_sessions {
            Some(pipe) => pipe,
            None => self
                .mcp_sessions
                .insert(nix::unistd::pipe2(nix::fcntl::OFlag::O_CLOEXEC)?),
        };
        Ok(reader.try_clone()?)
    }

    pub fn stop_captures(&mut self, output: Option<usize>, reason: &str) {
        for job in self.captures.extract_if(.., |c| {
            c.source
                .physical()
                .is_some_and(|i| output.is_none_or(|target| target == i))
        }) {
            let _ = job.answer.send(Reply::Error(reason.into()));
        }
    }

    pub fn pending(&self, source: CaptureSource) -> bool {
        self.captures
            .iter()
            .any(|c| c.source == source && c.submitted.is_none())
    }

    pub fn begin_capture(&mut self, source: CaptureSource, size: [u32; 2]) -> bool {
        let Some(job) = self.captures.iter_mut().find(|c| c.source == source) else {
            return false;
        };
        debug_assert!(job.submitted.is_none());
        job.submitted = Some(size);
        true
    }

    fn take_submitted(&mut self, source: CaptureSource) -> Option<Capture> {
        self.captures
            .extract_if(.., |c| c.source == source && c.submitted.is_some())
            .next()
    }

    pub fn cancel_capture(&mut self, source: CaptureSource) {
        // Locking may already have answered this request. Never consume its successor.
        if let Some(job) = self.take_submitted(source) {
            let _ = job.answer.send(Reply::Error("frame cancelled".into()));
        }
    }

    pub fn complete(&mut self, source: CaptureSource, result: Result<(u64, &[u8])>) -> Result<()> {
        let Some(job) = self.take_submitted(source) else {
            return result.map(|_| ());
        };
        let size = job
            .submitted
            .expect("A completed Control capture requires the dimensions recorded at submission");
        respond(
            job.answer,
            result.map(|(frame_id, pixels)| Reply::Frame {
                size,
                frame_id,
                pixels: pixels.to_vec(),
            }),
        )
    }

    pub fn surface_destroyed(&mut self, surface: &WlSurface) {
        for agent in &mut self.seats {
            if matches!(&agent.cursor, CursorImageStatus::Surface(root) if root == surface) {
                agent.cursor = CursorImageStatus::default_named();
            }
        }
    }

    pub fn cursor(&mut self, name: &str, image: CursorImageStatus) {
        if let Some(agent) = self.seats.iter_mut().find(|a| a.name == name) {
            agent.cursor = image;
        }
    }
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn refresh_view_styles(&mut self) -> Result<()> {
        let style = self.wm.label_style();
        for (&id, view) in &mut self.desktop.views {
            view.style = ViewStyle::new(&self.renderer, id, &view.name, view.icon, style)?;
        }
        for index in 0..self.controls.seats.len() {
            let seat = &self.controls.seats[index];
            self.controls.seats[index].tag = self.seat_tag(seat, seat.viewport)?;
        }
        Ok(())
    }

    fn seat_tag(&self, seat: &Agent, viewport: Option<usize>) -> Result<Option<TextureRef>> {
        let name = seat.owner.as_ref().unwrap_or(&seat.name);
        viewport
            .map(|id| {
                self.desktop.views[&id]
                    .style
                    .tag(&self.renderer, self.wm.label_style().0, name)
            })
            .transpose()
    }

    fn create_viewport(&mut self, name: &str, size: [u32; 2], icon: ViewportIcon) -> Result<usize> {
        if self.desktop.viewport_id(name).is_some() {
            return Err(format!("viewport name already in use: {name}").into());
        }
        let rect = axial_management::Rect::new([0; 2], size).ok_or("empty viewport")?;
        let view = self.desktop.prepare_viewport(
            &self.renderer,
            name.into(),
            size,
            icon,
            self.wm.label_style(),
        )?;
        let id = self.desktop.insert_viewport(view);
        self.wm.set_viewport(id, rect);
        self.control.publish_viewport(id, name, size);
        self.management.changed = true;
        Ok(id)
    }

    fn register_seat(
        &mut self,
        name: String,
        viewport: Option<usize>,
        keyboard: &KeyboardConfig,
    ) -> Result<usize> {
        let index = self.controls.seats.len();
        // WaylandControl and the WM already own the primary seat.
        if index != 0 {
            self.control.add_seat(&name, keyboard)?;
            self.inputs.push(crate::input::Input::new(
                keyboard.repeat_delay_ms,
                keyboard.repeat_rate,
            ));
            self.wm.add_seat();
        }
        self.controls.seats.push(Agent {
            name,
            connected: false,
            owner: None,
            viewport: None,
            pointer: self.desktop.pointer,
            cursor: CursorImageStatus::default_named(),
            tag: None,
        });
        self.assign_viewport(index, viewport)?;
        Ok(index)
    }

    pub(super) fn register_physical(
        &mut self,
        physical: &[PhysicalSeat],
        keyboard: &KeyboardConfig,
    ) -> Result<()> {
        self.controls.local_count = physical.len();
        for seat in physical {
            let i = self.register_seat(seat.name.clone(), Some(0), keyboard)?;
            self.controls.seats[i].owner = Some(seat.name.clone());
        }
        self.physical_seats = (0..physical.len()).collect();
        self.routes.configure(physical.iter().enumerate());
        Ok(())
    }

    pub(super) fn register_controls(
        &mut self,
        event_loop: &EventLoop<'_, Self>,
        keyboard: &KeyboardConfig,
        names: &[String],
        reserved: usize,
        capture: bool,
        headless: bool,
    ) -> Result<()> {
        if !capture && names.is_empty() && reserved == 0 {
            return Ok(());
        }
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("missing XDG_RUNTIME_DIR")?;
        let dir = std::fs::metadata(&runtime)?;
        if dir.uid() != nix::unistd::geteuid().as_raw() || dir.mode() & 0o077 != 0 {
            return Err(
                "control sockets require a private XDG_RUNTIME_DIR owned by the user".into(),
            );
        }
        let primary_input = names.iter().any(|s| s == "seat0");
        if primary_input && !headless {
            return Err("--agent seat0 requires --headless".into());
        }
        let mut unique: HashSet<_> = self
            .controls
            .seats
            .iter()
            .map(|seat| seat.name.as_str())
            .filter(|&name| name != "seat0")
            .collect();
        for name in names {
            if (capture && name == "views")
                || (reserved > 0 && (name == "pool" || name.starts_with("reserved-")))
                || !unique.insert(name)
                || !valid_name(name)
            {
                return Err(format!("invalid or duplicate agent seat {name:?}").into());
            }
        }
        let tx = self.control_channel(event_loop)?;
        if capture || primary_input {
            let access = if primary_input {
                Access::Control
            } else {
                Access::Observe
            };
            self.listen(event_loop, &tx, "seat0", 0..1, access)?;
        }
        for name in names.iter().filter(|s| *s != "seat0") {
            let id = self.create_viewport(name, self.desktop.size, ViewportIcon::Virtual)?;
            let index = self.register_seat(name.clone(), Some(id), keyboard)?;
            self.listen(event_loop, &tx, name, index..index + 1, Access::Control)?;
        }
        if reserved > 0 {
            let start = self.controls.seats.len();
            self.controls.pool_start = Some(start);
            for n in 1..=reserved {
                self.register_seat(format!("reserved-{n}"), None, keyboard)?;
            }
            self.listen(
                event_loop,
                &tx,
                "pool",
                start..start + reserved,
                Access::Control,
            )?;
        }
        if capture {
            self.listen(event_loop, &tx, "views", 0..0, Access::Control)?;
        }
        Ok(())
    }

    pub(super) fn register_greeter_controls(&self, event_loop: &EventLoop<'_, Self>) -> Result<()> {
        let tx = self.control_channel(event_loop)?;
        self.listen(event_loop, &tx, "views", 0..0, Access::Control)?;
        self.listen(event_loop, &tx, "pool", 0..1, Access::Control)
    }

    fn control_channel(
        &self,
        event_loop: &EventLoop<'_, Self>,
    ) -> Result<channel::Sender<Request>> {
        let handle = event_loop.handle();
        let (tx, rx) = channel::channel::<Request>();
        handle.insert_source(rx, |msg, _, rt| {
            rt.wake |= super::Wake::CONTROL;
            if let channel::Event::Msg(request) = msg {
                rt.process(|rt| match request {
                    Request::Views(view, answer) => respond(answer, rt.view_request(view)),
                    Request::Seat(index, command, answer) => rt.request(index, command, answer),
                    Request::Disconnect(index, access) => rt.disconnect(index, access),
                });
            }
        })?;
        Ok(tx)
    }

    fn listen(
        &self,
        event_loop: &EventLoop<'_, Self>,
        tx: &channel::Sender<Request>,
        name: &str,
        indices: std::ops::Range<usize>,
        access: Access,
    ) -> Result<()> {
        let socket = format!("axial-{name}.sock");
        let listener = ListeningSocket::bind(&socket)?;
        eprintln!("Axial {name} socket {socket}");
        let tx = tx.clone();
        event_loop.handle().insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            move |_, listener, rt| {
                rt.wake |= super::Wake::CONTROL;
                if let Some(stream) = listener.accept()? {
                    if let Some(login) = &rt.greeter {
                        use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
                        let peer = getsockopt(&stream, PeerCredentials)?;
                        if !login.owns_rd(peer.pid() as u32) {
                            return Ok(PostAction::Continue);
                        }
                    }
                    let index = indices.clone().find(|&i| {
                        !rt.controls.seats[i].connected
                            && (i == 0 || !rt.physical_seats.contains(&i))
                    });
                    if let Some(i) = index {
                        // Reserve before the connection's first claim, until cleanup on the event loop.
                        rt.controls.seats[i].connected = true;
                    } else if !indices.is_empty() {
                        return Ok(PostAction::Continue);
                    }
                    let tx = tx.clone();
                    std::thread::Builder::new()
                        .name(socket.clone())
                        .spawn(move || {
                            if let Err(err) = socket::serve(stream, index, access, &tx) {
                                eprintln!("axial: control connection: {err}");
                            }
                            if let Some(index) = index {
                                // Queue release before the next user can claim this seat.
                                let _ = tx.send(Request::Disconnect(index, access));
                            }
                        })?;
                }
                Ok(PostAction::Continue)
            },
        )?;
        Ok(())
    }

    pub(super) fn apply_physical_seats(&mut self, plan: Vec<(usize, PhysicalSeat)>) -> Result<()> {
        let slots: Vec<usize> = plan.iter().map(|(i, _)| *i).collect();
        for pos in 1..self.physical_seats.len() {
            let i = self.physical_seats[pos];
            if !slots.contains(&i) {
                self.with_seat(i, |rt| -> Result<()> {
                    rt.release_seat()?;
                    rt.end_route(i, RouteChange::ReturnSeat);
                    Ok(())
                })?;
            }
        }
        for (i, seat) in &plan {
            let added = !self.physical_seats.contains(i);
            let slot = &mut self.controls.seats[*i];
            if added || slot.owner.as_ref() != Some(&seat.name) {
                slot.owner = Some(seat.name.clone());
                let viewport = slot.viewport.unwrap_or(self.desktop.active);
                self.assign_viewport(*i, Some(viewport))?;
            }
            if added {
                self.connect_input_method(*i);
                self.with_seat(*i, |rt| {
                    rt.refresh_focus();
                    rt.repoint(Clock::<Monotonic>::new().now().as_millis())
                })?;
            }
        }
        self.routes.configure(plan.iter().map(|(i, s)| (*i, s)));
        self.physical_seats = slots;
        Ok(())
    }

    pub(super) fn connect_input_methods(&mut self) {
        for index in 0..self.controls.pool_start.unwrap_or(self.inputs.len()) {
            self.connect_input_method(index);
        }
    }

    fn connect_input_method(&mut self, index: usize) {
        if let Err(error) = self.clients.connect_input_method(&mut self.control, index) {
            eprintln!("axial: cannot connect Fcitx5 for seat {index}: {error}");
        }
    }

    pub(super) fn assign_viewport(&mut self, index: usize, viewport: Option<usize>) -> Result<()> {
        self.controls.seats[index].tag = self.seat_tag(&self.controls.seats[index], viewport)?;
        self.controls.seats[index].viewport = viewport;
        self.desktop.dirty |= Damage::WM | Damage::CURSOR;
        self.control
            .set_seat_source(index, viewport.map(|id| self.desktop.capture_source(id)));
        Ok(())
    }

    pub(crate) fn input_locked(&self) -> bool {
        self.control.locked() && !self.control.independent_seat(self.control.selected_seat())
    }

    pub(super) fn lock_changed(&mut self) -> Result<()> {
        for index in 0..self.inputs.len() {
            if !self.control.independent_seat(index) {
                self.reset_input(index)?;
                self.management.disconnect(index, false);
            }
        }
        if self.control.locked() {
            self.controls.stop_captures(None, "session locked");
            self.management
                .stop_stats(|id| self.desktop.output_for(id).is_some(), "Session locked");
        }
        self.management.changed = true;
        self.desktop.dirty |= Damage::OUTPUT;
        Ok(())
    }

    fn visible_views(&self) -> impl Iterator<Item = (usize, &crate::desktop::Viewport, bool)> {
        self.desktop.views.iter().filter_map(|(&id, view)| {
            let physical = self.desktop.output_for(id).is_some();
            (!physical || !self.control.locked()).then_some((id, view, physical))
        })
    }

    fn view_names(&self) -> Vec<String> {
        self.visible_views()
            .map(|(_, view, _)| view.name.clone())
            .collect()
    }

    pub(super) fn viewports(&self) -> Vec<ViewportInfo> {
        self.visible_views()
            .map(|(id, view, physical)| {
                let camera = self.wm.camera(id);
                let [left, top] =
                    [0, 1].map(|i| camera.origin[i] as f64 + camera.fractional_offset[i]);
                let size = view.size.map(|n| f64::from(n) / camera.scale);
                ViewportInfo {
                    name: view.name.clone(),
                    physical,
                    size: view.size,
                    origin: self.wm.viewport(id).origin(),
                    zoom: camera.scale,
                    visible: [[left, top - size[1]], size],
                }
            })
            .collect()
    }

    fn view_request(&mut self, request: ViewRequest) -> Result<Reply> {
        if let Some(login) = &self.greeter {
            let active = self.desktop.active;
            let name = &self.desktop.views[&active].name;
            match &request {
                ViewRequest::List => {
                    let source = self.desktop.capture_source(active);
                    let names = self
                        .control
                        .capture_generation(source)
                        .map(|_| name.clone());
                    return Ok(Reply::List(names.into_iter().collect()));
                }
                ViewRequest::Open(view) if view == name => {
                    if !login.seat.can_open() {
                        return Err("login screen already in use".into());
                    }
                    return self.open_view(active);
                }
                _ => return Err("only the active greeter viewport can be shared".into()),
            }
        }
        let id = match request {
            ViewRequest::List => return Ok(Reply::List(self.view_names())),
            ViewRequest::Mcp => return Ok(Reply::Mcp(self.controls.mcp_session()?)),
            ViewRequest::Current => self.desktop.active,
            ViewRequest::Open(name) => self.desktop.viewport_id(&name).ok_or("unknown viewport")?,
            ViewRequest::Create(name, size, icon) => {
                if matches!(icon, ViewportIcon::Mcp) && !self.controls.mcp_enabled {
                    return Err("MCP is disabled".into());
                }
                self.renderer.validate_viewport(size)?;
                let id = self.create_viewport(&name, size, icon)?;
                self.controls.temporary.insert(id);
                id
            }
        };
        self.open_view(id)
    }

    fn open_view(&mut self, id: usize) -> Result<Reply> {
        let source = self.desktop.capture_source(id);
        let (fd, output) = self.control.viewport_socket(source)?;
        let generation = self
            .control
            .capture_generation(source)
            .ok_or("Control viewport socket opened without a published capture generation")?;
        let view = &self.desktop.views[&id];
        Ok(Reply::View {
            fd,
            id,
            output,
            size: view.size,
            generation,
            name: view.name.clone(),
        })
    }

    fn view_in_use(&self, id: usize) -> bool {
        self.controls.seats.iter().any(|s| s.viewport == Some(id))
            || self
                .controls
                .captures
                .iter()
                .any(|c| c.source == CaptureSource::Virtual(id))
            || self.control.capture_in_use(CaptureSource::Virtual(id))
    }

    pub(super) fn collect_temporary_views(&mut self) {
        let unused: Vec<_> = self
            .controls
            .temporary
            .iter()
            .copied()
            .filter(|&id| !self.view_in_use(id))
            .collect();
        for id in unused {
            self.destroy_viewport(id);
        }
    }

    // Pool slots are reused. Only the current claim may activate a virtual binding.
    pub(super) fn shortcut_seats(&self) -> Vec<(usize, String)> {
        self.controls
            .seats
            .iter()
            .enumerate()
            .filter_map(|(i, seat)| {
                if self.physical_seats.contains(&i) {
                    Some((i, self.seat_label(i)))
                } else if self.controls.pool_start.is_some_and(|start| i >= start) {
                    seat.owner
                        .as_ref()
                        .map(|name| (i, format!("virtual:{name}")))
                } else if i >= self.controls.local_count {
                    Some((i, format!("virtual:{}", seat.name)))
                } else {
                    None
                }
            })
            .collect()
    }

    pub(super) fn seat_label(&self, index: usize) -> String {
        let seat = &self.controls.seats[index];
        match &seat.owner {
            Some(owner) if self.physical_seats.contains(&index) => owner.clone(),
            Some(owner) => format!("{owner} ({})", seat.name),
            None => seat.name.clone(),
        }
    }

    pub(super) fn assigned_seat(&self, name: &str) -> Option<usize> {
        if name == "seat0" {
            return Some(0);
        }
        self.controls
            .seats
            .iter()
            .position(|seat| seat.name == name && seat.viewport.is_some())
    }

    pub(super) fn clear_window_focus(&mut self, id: WindowId) -> Result<()> {
        for index in 0..self.inputs.len() {
            if self.inputs[index].window == Some(id) {
                self.inputs[index].window = None;
                self.with_seat(index, |rt| {
                    rt.refresh_focus();
                    rt.update(Event::FocusLost)
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn refresh_all_focus(&mut self) {
        for index in 0..self.inputs.len() {
            if index == 0 || self.controls.seats[index].viewport.is_some() {
                self.with_seat(index, Self::refresh_focus);
            }
        }
    }

    // Camera changes alone must not cancel composition in a focused field.
    pub(super) fn refresh_focus(&mut self) {
        if self.control.keyboard_is_grabbed() {
            return;
        }
        let index = self.control.selected_seat();
        let view = &self.desktop.views[&self.seat_viewport(index)];
        let target = view
            .exclusive_layer(index)
            .or_else(|| {
                self.control
                    .keyboard_focus()
                    .filter(|s| view.focusable_layer(s, index))
            })
            .or_else(|| {
                let top = self.desktop.windows().get(&self.inputs[index].window?)?;
                let root = top.wl_surface();
                self.desktop
                    .surfaces
                    .contains_key(root)
                    .then(|| root.clone())
            });
        self.set_focus(target);
    }

    fn request(&mut self, index: usize, command: Command, answer: Answer) -> Result<()> {
        if let Some(login) = &mut self.greeter {
            let id = self.desktop.active;
            let source = self.desktop.capture_source(id);
            let Some(generation) = self.control.capture_generation(source) else {
                return respond(answer, Err("greeter viewport unavailable".into()));
            };
            let request = login.seat.authorize(
                command,
                (id, generation),
                &self.desktop.views[&id].name,
                || {
                    self.routes.idle()
                        && self.inputs[0].idle()
                        && !self.control.pointer_is_grabbed()
                        && !self.control.keyboard_is_grabbed()
                },
            );
            let reply = match request {
                Ok(LoginRequest::Claim) => Ok(Reply::Claimed("seat0".into())),
                Ok(LoginRequest::Attach) => Ok(Reply::Done),
                Ok(LoginRequest::Input(_)) if self.input_locked() => Err("session locked".into()),
                Ok(LoginRequest::Input(input)) => self.deliver_input(input),
                Err(error) => Err(error),
            };
            respond(answer, reply)?;
            return self.drain_wayland();
        }
        let seat = &self.controls.seats[index];
        if self.controls.pool_start.is_some_and(|start| index >= start) && seat.owner.is_none() {
            let Action::Claim(name) = command.action else {
                return respond(answer, Err("expected claim NAME".into()));
            };
            if name == "seat0"
                || self
                    .controls
                    .seats
                    .iter()
                    .any(|s| s.name == name || s.owner.as_ref() == Some(&name))
            {
                return respond(answer, Err("expected claim NAME with a unique name".into()));
            }
            self.connect_input_method(index);
            let seat = &mut self.controls.seats[index];
            seat.owner = Some(name);
            let claimed = seat.name.clone();
            self.refresh_shortcut_seats();
            return respond(answer, Ok(Reply::Claimed(claimed)));
        }
        if let Action::Capture(name) = command.action {
            let id = match name {
                Some(name) => self.desktop.viewport_id(&name),
                None if index == 0 => Some(self.desktop.active),
                None => seat.viewport,
            };
            let Some(id) = id else {
                return respond(answer, Err("unknown or unassigned viewport".into()));
            };
            let source = self.desktop.capture_source(id);
            if let Some(i) = source.physical() {
                if self.control.locked() {
                    return respond(answer, Err("session locked".into()));
                }
                if !self.desktop.outputs[i].connected {
                    return respond(answer, Err("output disconnected".into()));
                }
            }
            self.controls.captures.push(Capture {
                source,
                answer,
                submitted: None,
            });
            return Ok(());
        }
        let old = seat.viewport;
        let result = self.with_seat(index, |rt| {
            let result = rt.command(index, command);
            let viewport = rt.controls.seats[index].viewport;
            if viewport != old {
                let change = if viewport.is_some() {
                    RouteChange::Viewport
                } else {
                    RouteChange::Reset
                };
                rt.end_route(index, change);
            }
            result
        });
        respond(answer, result)?;
        self.drain_wayland()
    }

    fn disconnect(&mut self, index: usize, access: Access) -> Result<()> {
        self.controls.seats[index].connected = false;
        // A read-only observer never owned the physical keyboard or its grabs.
        if access == Access::Observe {
            return Ok(());
        }
        if let Some(login) = &mut self.greeter {
            self.stop |= login.seat.disconnect_requires_restart();
            return Ok(());
        }
        self.with_seat(index, |rt| {
            let result = rt.release_seat();
            let pooled = rt.controls.pool_start.is_some_and(|start| index >= start);
            rt.end_route(
                index,
                if pooled {
                    RouteChange::ReturnSeat
                } else {
                    RouteChange::Reset
                },
            );
            result
        })?;
        self.drain_wayland()
    }

    fn release_seat(&mut self) -> Result<()> {
        let index = self.control.selected_seat();
        let time = Clock::<Monotonic>::new().now().as_millis();
        if index != 0 {
            self.inputs[index].window = None;
            if self.input_locked() {
                self.control.focus(None);
            } else {
                self.set_focus(None);
            }
        }
        self.cancel_input(time)?;
        let seat = &mut self.controls.seats[index];
        if index != 0 && seat.owner.take().is_some() {
            self.control.pointer_motion(seat.pointer, None, time, None);
            seat.pointer = self.desktop.pointer;
            seat.cursor = CursorImageStatus::default_named();
            self.assign_viewport(index, None)?;
            self.refresh_shortcut_seats();
        }
        Ok(())
    }

    fn end_route(&mut self, index: usize, change: RouteChange) {
        self.management
            .disconnect(index, matches!(change, RouteChange::ReturnSeat));
        if !matches!(change, RouteChange::Viewport) {
            self.clients.forget_seat(index);
            self.window_seats.retain(|_, seat| *seat != index);
            self.control.reset_activation();
        }
        self.control.release_routes(change);
    }

    fn destroy_viewport(&mut self, id: usize) {
        self.controls.temporary.remove(&id);
        self.control.unpublish_viewport(id);
        self.desktop.views.remove(&id);
        self.wm.remove_viewport(id);
        self.management.changed = true;
        self.desktop.dirty |= Damage::WM;
    }

    fn command(&mut self, index: usize, command: Command) -> Result<Reply> {
        let Command { target, action } = command;
        // Authorize the same viewport that attach will use.
        let assigned = match &action {
            Action::Assign(name) => name
                .as_deref()
                .map(|n| self.desktop.viewport_id(n).ok_or("unknown viewport"))
                .transpose()?,
            _ => self.controls.seats[index].viewport,
        };
        let primary = index == 0;
        if let Some((id, generation)) = target
            && (primary
                || assigned != Some(id)
                || self
                    .control
                    .capture_generation(self.desktop.capture_source(id))
                    != Some(generation))
        {
            return Err("viewport changed or unavailable".into());
        }
        let locked = self.input_locked();
        let seat = &mut self.controls.seats[index];
        match action {
            Action::List => return Ok(Reply::List(self.view_names())),
            Action::Destroy(name) if !primary => {
                let id = self.desktop.viewport_id(&name).ok_or("unknown viewport")?;
                if self.desktop.output_for(id).is_some() {
                    return Err("cannot destroy a display output".into());
                }
                if self.view_in_use(id) {
                    return Err("viewport still in use".into());
                }
                self.destroy_viewport(id);
            }
            Action::Create(name) if !primary => {
                let id = self.create_viewport(&name, self.desktop.size, ViewportIcon::Virtual)?;
                return Ok(Reply::Created(id));
            }
            Action::Assign(_) if !primary => {
                if !self.inputs[index].idle()
                    || self.control.pointer_is_grabbed()
                    || self.control.keyboard_is_grabbed()
                {
                    return Err("cannot reassign while input is held or grabbed".into());
                }
                if assigned.is_some_and(|id| {
                    self.control.locked() && self.desktop.output_for(id).is_some()
                }) {
                    return Err("session locked".into());
                }
                if assigned == seat.viewport {
                    return Ok(Reply::Done);
                }
                if assigned.is_none() {
                    self.inputs[index].window = None;
                    self.set_focus(None);
                }
                self.assign_viewport(index, assigned)?;
                let time = Clock::<Monotonic>::new().now().as_millis();
                let seat = &mut self.controls.seats[index];
                self.control.pointer_motion(seat.pointer, None, time, None);
                if let Some(id) = assigned {
                    seat.pointer = self.desktop.views[&id].size.map(|n| f64::from(n) / 2.);
                    self.repoint(time)?;
                    self.refresh_focus();
                }
            }

            _ if locked => return Err("session locked".into()),
            _ if seat.viewport.is_none() => return Err("seat has no viewport".into()),
            Action::Input(input) => return self.deliver_input(input),
            Action::Info => {
                let (id, pointer) = self.input_target();
                let focus = self
                    .desktop
                    .view_for(&self.control, id)
                    .focused_window
                    .map_or(0, |w| w.get());
                return Ok(Reply::Info {
                    size: self.desktop.views[&id].size,
                    pointer,
                    origin: self.wm.viewport(id).origin(),
                    scale: self.wm.camera(id).scale,
                    focus,
                });
            }
            Action::Viewports if !primary => return Ok(Reply::Viewports(self.viewports())),
            Action::Windows if !primary => {
                let view = self.desktop.view_for(&self.control, self.input_target().0);
                return Ok(Reply::Windows(view.window_list(&self.wm)));
            }
            Action::Wmc(command) if !primary => {
                let view = self.desktop.view_for(&self.control, self.input_target().0);
                let plan =
                    self.execute_command(&self.wm.management_state(&view), &command, None)?;
                return Ok(Reply::Wmc(plan));
            }
            Action::Camera(command) if !primary => {
                let viewport = self.input_target().0;
                match command {
                    CameraCommand::Zoom(scale) => self.wm.zoom_viewport(viewport, scale),
                    CameraCommand::View(xy) | CameraCommand::Pan(xy) => {
                        let current = self.wm.viewport(viewport);
                        let rect = if matches!(command, CameraCommand::Pan(_)) {
                            current.translated(xy)
                        } else {
                            axial_management::Rect::new(xy, current.size())
                        }
                        .ok_or("viewport outside World")?;
                        self.wm.set_viewport(viewport, rect);
                        self.management.changed = true;
                    }
                }
                self.desktop.dirty |= Damage::WM;
                let time = Clock::<Monotonic>::new().now().as_millis();
                // A shared camera moves the scene under every attached pointer.
                if self.desktop.active == viewport {
                    self.with_seat(0, |rt| rt.repoint(time))?;
                }
                self.repoint_agents(viewport, time)?;
            }
            _ => return Err("invalid command or arguments".into()),
        }
        Ok(Reply::Done)
    }

    // Both endpoints deliver the same input, but the login UI never sees
    // desktop commands, capture requests or arbitrary seat assignments.
    fn deliver_input(&mut self, input: SeatInput) -> Result<Reply> {
        let now = Clock::<Monotonic>::new().now();
        let time = now.as_millis();
        let index = self.control.selected_seat();
        match input {
            SeatInput::Text(text) => self.control.commit_text(text)?,
            SeatInput::Move([x, y]) | SeatInput::Motion([x, y]) => {
                let (id, [px, py]) = self.input_target();
                let (pos, delta) = if matches!(input, SeatInput::Motion(_)) {
                    ([px + x, py + y], (x, y).into())
                } else {
                    let [width, height] = self.desktop.views[&id].size;
                    if !(0. ..f64::from(width)).contains(&x)
                        || !(0. ..f64::from(height)).contains(&y)
                    {
                        return Err("pointer outside viewport".into());
                    }
                    ([x, y], (x - px, y - py).into())
                };
                let event = RelativeMotionEvent {
                    delta,
                    delta_unaccel: delta,
                    utime: Duration::from(now).as_micros() as u64,
                };
                self.motion(pos, Some(event), time)?;
            }
            SeatInput::Button(code, pressed) => {
                check_transition(self.inputs[index].button_down(code), pressed)?;
                self.button(code, pressed, time)?;
            }
            SeatInput::Key(code, pressed) => {
                check_transition(self.inputs[index].key_down(code), pressed)?;
                let state = if pressed {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                self.key(code.into(), state, time)?;
            }
            SeatInput::Scroll(delta) => {
                let mut frame = AxisFrame::new(time).source(AxisSource::Wheel);
                for (axis, d) in [Axis::Horizontal, Axis::Vertical].into_iter().zip(delta) {
                    if d != 0 {
                        frame = frame.value(axis, f64::from(d) * 15.).v120(axis, d * 120);
                    }
                }
                self.axis(delta.map(|n| f64::from(n) * 15.), frame, time)?;
            }
        }
        Ok(Reply::Done)
    }

    pub(super) fn repoint_agents(&mut self, viewport: usize, time: u32) -> Result<()> {
        let size = self.desktop.views[&viewport].size;
        for index in 1..self.controls.seats.len() {
            let seat = &mut self.controls.seats[index];
            if seat.viewport == Some(viewport) {
                seat.pointer = [0, 1].map(|i| seat.pointer[i].min(f64::from(size[i]).next_down()));
                self.with_seat(index, |rt| rt.repoint(time))?;
            }
        }
        Ok(())
    }
}

fn check_transition(held: bool, pressed: bool) -> Result<()> {
    if held == pressed {
        return Err("invalid or unpaired input transition".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Controls, PhysicalSeat};

    #[test]
    #[ignore = "requires Vulkan 1.3, no active display required"]
    fn closing_an_observer_preserves_the_physical_key_until_its_owner_disconnects()
    -> crate::Result<()> {
        use super::{Access, KeyState, KeyboardConfig};
        let mut rt = crate::runtime::tests::physical_runtime()?;
        rt.register_physical(&[PhysicalSeat::default()], &KeyboardConfig::default())?;
        rt.key(38u32.into(), KeyState::Pressed, 1)?;
        rt.disconnect(0, Access::Observe)?;
        assert!(rt.inputs[0].key_down(38));
        rt.disconnect(0, Access::Control)?;
        assert!(rt.inputs[0].idle());
        Ok(())
    }

    #[test]
    fn greeter_input_is_bound_to_one_successful_attach() -> crate::Result<()> {
        use super::{Action, Command, GreeterSeat, LoginRequest, SeatInput};
        let mut seat = GreeterSeat::default();
        let mut send = |action, target, active, idle| {
            seat.authorize(Command { target, action }, active, "panel", || idle)
        };
        let active = (2, 7);
        let attach = || Action::Assign(Some("panel".into()));
        let key = || Action::Input(SeatInput::Key(38, true));
        assert!(send(attach(), Some(active), active, true).is_err());
        let claim = Action::Claim("remote".into());
        assert!(matches!(
            send(claim, None, active, true)?,
            LoginRequest::Claim
        ));
        assert!(send(attach(), Some(active), active, false).is_err());
        assert!(send(key(), Some(active), active, true).is_err());
        assert!(matches!(
            send(attach(), Some(active), active, true)?,
            LoginRequest::Attach
        ));
        assert!(matches!(
            send(key(), Some(active), active, false)?,
            LoginRequest::Input(_)
        ));
        assert!(send(key(), None, active, true).is_err());
        for denied in [
            Action::Wmc("help".into()),
            Action::Capture(None),
            Action::Input(SeatInput::Move([10., 10.])),
        ] {
            assert!(send(denied, Some(active), active, true).is_err());
        }
        // Republishing the same output must revoke the old connection even if
        // it guesses the new generation or tries another attach.
        let next = (2, 8);
        assert!(send(key(), Some(active), next, true).is_err());
        assert!(send(key(), Some(next), next, true).is_err());
        assert!(send(attach(), Some(next), next, true).is_err());
        assert!(!seat.can_open());
        assert!(seat.disconnect_requires_restart());
        assert!(!seat.can_open());

        // A probe does not consume the login attempt. A late disconnect
        // from a pending claim must never undo a local takeover.
        let mut probe = GreeterSeat::Attached {
            target: active,
            used: false,
        };
        assert!(!probe.disconnect_requires_restart());
        assert!(probe.can_open());
        // A key already queued when the VT was suspended must not reach the UI.
        let queued = Command {
            target: Some(active),
            action: key(),
        };
        assert!(probe.authorize(queued, active, "panel", || true).is_err());
        let mut local = GreeterSeat::Local;
        assert!(!local.disconnect_requires_restart());
        assert!(!local.can_open());
        Ok(())
    }

    #[test]
    fn a_late_frame_after_lock_cannot_satisfy_a_new_request() -> crate::Result<()> {
        use super::{Capture, CaptureSource, Reply, mpsc};
        let mut controls = Controls::default();
        let queue = |controls: &mut Controls, source| {
            let (answer, replies) = mpsc::channel();
            controls.captures.push(Capture {
                source,
                answer,
                submitted: None,
            });
            replies
        };
        let screen = CaptureSource::Physical(0);
        let view = CaptureSource::Virtual(1);
        let old = queue(&mut controls, screen);
        let waiting = queue(&mut controls, screen);
        let virtual_copy = queue(&mut controls, view);
        assert!(controls.begin_capture(screen, [1, 1]));
        controls.stop_captures(None, "session locked");
        assert!(matches!(old.try_recv()?, Reply::Error(_)));
        assert!(matches!(waiting.try_recv()?, Reply::Error(_)));

        let new = queue(&mut controls, screen);
        controls.cancel_capture(screen);
        controls.complete(screen, Ok((1, &[0; 4])))?;
        assert!(matches!(new.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(controls.begin_capture(view, [1, 1]));
        controls.complete(view, Ok((2, &[1; 4])))?;
        assert!(matches!(
            virtual_copy.try_recv()?,
            Reply::Frame { frame_id: 2, .. }
        ));
        assert!(controls.begin_capture(screen, [1, 1]));
        let next = queue(&mut controls, screen);
        controls.cancel_capture(screen);
        assert!(matches!(new.try_recv()?, Reply::Error(_)));
        assert!(controls.begin_capture(screen, [1, 1]));
        let pending = queue(&mut controls, screen);
        let other = queue(&mut controls, CaptureSource::Physical(1));
        controls.stop_captures(Some(0), "output disconnected");
        assert!(matches!(next.try_recv()?, Reply::Error(_)));
        assert!(matches!(pending.try_recv()?, Reply::Error(_)));
        assert!(matches!(other.try_recv(), Err(mpsc::TryRecvError::Empty)));
        Ok(())
    }

    #[test]
    fn reload_keeps_matching_seats_and_skips_connected_pool_slots() -> crate::Result<()> {
        let mut controls = Controls {
            local_count: 2,
            pool_start: Some(3),
            ..Default::default()
        };
        for name in ["Desk", "Guest", "agent", "reserved-1", "reserved-2"] {
            controls.seats.push(super::Agent {
                name: name.into(),
                connected: name == "reserved-1", // accepted, claim not received yet
                owner: (name == "Guest").then(|| name.to_owned()),
                viewport: None,
                pointer: [0.; 2],
                cursor: super::CursorImageStatus::default_named(),
                tag: None,
            });
        }
        let mut next = ["Desk", "New", "Guest", "Fourth"].map(|name| PhysicalSeat {
            name: name.to_owned(),
            devices: vec![],
        });
        assert!(controls.physical_plan(&next)?.is_none());
        let plan = controls
            .physical_plan(&next[..3])?
            .expect("one unused slot");
        assert_eq!(plan.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 4, 1]);
        next[1].name = "agent".into();
        assert!(controls.physical_plan(&next[..3]).is_err());
        Ok(())
    }

    #[test]
    fn disabling_mcp_revokes_idle_hosts_even_after_reenable() -> crate::Result<()> {
        use nix::poll::{PollFd, PollFlags, poll};
        use std::os::fd::{AsFd, OwnedFd};

        let ready = |fd: &OwnedFd, timeout: u16| {
            poll(&mut [PollFd::new(fd.as_fd(), PollFlags::POLLIN)], timeout)
        };
        let mut controls = Controls::default();
        controls.set_mcp(true);
        let first = controls.mcp_session()?;
        let second = controls.mcp_session()?;
        controls.set_mcp(true);
        assert_eq!(ready(&first, 0)?, 0);
        controls.set_mcp(false);
        assert!(controls.mcp_session().is_err());
        controls.set_mcp(true);
        let new = controls.mcp_session()?;
        // A concurrent fork holds the CLOEXEC writer until exec. Wait for EOF
        // as the host does, but fail if an old session stays open.
        for old in [first, second] {
            assert_eq!(ready(&old, 1000)?, 1);
            assert_eq!(nix::unistd::read(old, &mut [0])?, 0);
        }
        assert_eq!(ready(&new, 0)?, 0);
        Ok(())
    }
}
