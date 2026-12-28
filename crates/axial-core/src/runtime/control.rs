//! Opt-in local endpoints. One connection and one outstanding request per seat.
//! Socket reads and slow consumers never block Wayland or the renderer.
use crate::desktop::Damage;
use crate::{
    desktop::{ViewStyle, ViewportIcon},
    draw::{Cursor, CursorMotion, DrawList},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{fs::MetadataExt, net::UnixStream},
    sync::mpsc,
    time::{Duration, Instant},
};

use axial_management::control::{self, ViewportInfo, valid_name};
use axial_renderer::{FrameReadback, TextureRef};
use axial_wl::{CaptureSource, RouteChange};
use calloop::{EventLoop, Interest, Mode, PostAction, channel, generic::Generic};
use nix::sys::socket::{ControlMessage, MsgFlags, sendmsg};
use smithay::{
    backend::input::{Axis, AxisSource, KeyState},
    input::pointer::{AxisFrame, CursorImageStatus, RelativeMotionEvent},
    reexports::wayland_server::ListeningSocket,
    utils::{Clock, Monotonic},
};
use std::os::fd::{AsRawFd, OwnedFd};

use super::{KeyboardConfig, Runtime, WindowManager, WlSurface};
use crate::{Camera, Layout, Result};

enum Reply {
    Descriptor(OwnedFd, String),
    Line(String),
    Frame([u32; 2], FrameReadback),
}
type Answer = mpsc::Sender<Reply>;
type Request = (Option<usize>, String, Answer);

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
    pending: VecDeque<(usize, Answer)>,
    submitted: HashMap<usize, (usize, [u32; 2], Answer)>,
}

impl Controls {
    // Keep the same wl_seat (including its focus) across reorder and rename.
    // Only idle pool slots can extend the startup set of physical seats.
    pub(super) fn physical_plan(
        &self,
        seats: &[crate::PhysicalSeat],
    ) -> Result<Option<Vec<(usize, crate::PhysicalSeat)>>> {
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
                            free.next().expect("checked physical seat capacity")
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

    pub(super) fn stop_captures(&mut self, physical: impl Fn(usize) -> bool, reason: &str) {
        let keep = |id, sender: &Answer| {
            if physical(id) {
                let _ = sender.send(Reply::Line(format!("ERR {reason}")));
                return false;
            }
            true
        };
        self.pending.retain(|(id, sender)| keep(*id, sender));
        self.submitted
            .retain(|_, (id, _, sender)| keep(*id, sender));
    }

    pub fn pending(&self, id: usize) -> bool {
        self.pending.iter().any(|(i, ..)| *i == id)
    }

    pub fn begin_capture(&mut self, viewport: usize, output: usize, size: [u32; 2]) -> bool {
        let Some(at) = self.pending.iter().position(|(id, ..)| *id == viewport) else {
            return false;
        };
        let (_, sender) = self
            .pending
            .remove(at)
            .expect("pending capture remains present at its located index");
        self.submitted.insert(output, (viewport, size, sender));
        true
    }

    pub fn local_readback(
        &self,
        output: usize,
        frame_id: u64,
        pixels: &[u8],
    ) -> Option<FrameReadback> {
        self.submitted.contains_key(&output).then(|| FrameReadback {
            frame_id,
            pixels: pixels.to_vec(),
        })
    }

    pub fn complete(&mut self, output: usize, result: Result<FrameReadback>) -> Result<()> {
        let Some((_, size, sender)) = self.submitted.remove(&output) else {
            return result.map(|_| ());
        };
        let reply = match result {
            Ok(frame) => Reply::Frame(size, frame),
            Err(e) if axial_renderer::is_device_lost(e.as_ref()) => return Err(e),
            Err(e) => Reply::Line(format!("ERR {e}")),
        };
        let _ = sender.send(reply);
        Ok(())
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

impl<W: WindowManager> Runtime<W> {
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
        physical: &[crate::PhysicalSeat],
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
        let handle = event_loop.handle();
        let (tx, rx) = channel::channel::<Request>();
        handle.insert_source(rx, |msg, _, rt| {
            rt.wake |= super::Wake::CONTROL;
            if let channel::Event::Msg((index, line, answer)) = msg {
                rt.process(|rt| match index {
                    Some(index) => rt.request(index, &line, answer),
                    None => {
                        let reply = match rt.view_request(&line) {
                            Ok(reply) => reply,
                            Err(e) if axial_renderer::is_device_lost(e.as_ref()) => return Err(e),
                            Err(e) => Reply::Line(format!("ERR {e}")),
                        };
                        let _ = answer.send(reply);
                        Ok(())
                    }
                });
            }
        })?;
        if capture || primary_input {
            self.listen(event_loop, &tx, "seat0", 0..1, !primary_input)?;
        }
        for name in names.iter().filter(|s| *s != "seat0") {
            if self.desktop.viewport_id(name).is_some() {
                return Err(format!("agent name conflicts with viewport {name:?}").into());
            }
            let id = self.create_viewport(name, self.desktop.size, ViewportIcon::Virtual)?;
            let index = self.register_seat(name.clone(), Some(id), keyboard)?;
            self.listen(event_loop, &tx, name, index..index + 1, false)?;
        }
        if reserved > 0 {
            let start = self.controls.seats.len();
            self.controls.pool_start = Some(start);
            for n in 1..=reserved {
                self.register_seat(format!("reserved-{n}"), None, keyboard)?;
            }
            self.listen(event_loop, &tx, "pool", start..start + reserved, false)?;
        }
        if capture {
            self.listen(event_loop, &tx, "views", 0..0, false)?;
        }
        Ok(())
    }

    fn listen(
        &self,
        event_loop: &EventLoop<'_, Self>,
        tx: &channel::Sender<Request>,
        name: &str,
        indices: std::ops::Range<usize>,
        readonly: bool,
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
                            if let Err(err) = serve(stream, index, readonly, &tx) {
                                eprintln!("axial: control connection: {err}");
                            }
                            if index.is_some() {
                                // Queue release before the next user can claim this seat.
                                let _ = tx.send((index, String::new(), mpsc::channel().0));
                            }
                        })?;
                }
                Ok(PostAction::Continue)
            },
        )?;
        Ok(())
    }

    pub(super) fn apply_physical_seats(
        &mut self,
        plan: Vec<(usize, crate::PhysicalSeat)>,
    ) -> Result<()> {
        let slots: std::rc::Rc<[usize]> = plan.iter().map(|(i, _)| *i).collect();
        for &i in self.physical_seats.clone().iter().skip(1) {
            if !slots.contains(&i) {
                self.on_physical_seat(i, |rt| {
                    rt.release_seat(i)?;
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
                self.on_physical_seat(*i, |rt| {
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
            self.controls
                .stop_captures(|id| self.desktop.output_for(id).is_some(), "session locked");
        }
        self.desktop.dirty |= Damage::OUTPUT;
        Ok(())
    }

    fn visible_views(&self) -> impl Iterator<Item = (usize, &crate::desktop::Viewport, bool)> {
        self.desktop.views.iter().filter_map(|(&id, view)| {
            let physical = self.desktop.output_for(id).is_some();
            (!physical || !self.control.locked()).then_some((id, view, physical))
        })
    }

    fn view_names(&self) -> String {
        self.visible_views()
            .map(|(_, view, _)| view.name.as_str())
            .collect::<Vec<_>>()
            .join(" ")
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

    fn view_request(&mut self, line: &str) -> Result<Reply> {
        let words = line.split_ascii_whitespace().collect::<Vec<_>>();
        let id = match words.as_slice() {
            ["list"] => return Ok(Reply::Line(format!("OK {}", self.view_names()))),
            ["mcp"] => {
                return Ok(Reply::Descriptor(
                    self.controls.mcp_session()?,
                    "mcp".into(),
                ));
            }
            ["current"] => self.desktop.active,
            ["open", name] => self.desktop.viewport_id(name).ok_or("unknown viewport")?,
            ["create", name, extent, tag @ ..] => {
                let icon = match tag {
                    [] => ViewportIcon::Virtual,
                    ["mcp"] if !self.controls.mcp_enabled => return Err("MCP is disabled".into()),
                    ["mcp"] => ViewportIcon::Mcp,
                    ["rd"] => ViewportIcon::Remote,
                    _ => return Err("expected a viewport icon of mcp or rd".into()),
                };
                let (w, h) = extent.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
                let size = [w.parse()?, h.parse()?];
                if !valid_name(name) || self.desktop.viewport_id(name).is_some() {
                    return Err("expected a unique viewport NAME".into());
                }
                self.renderer.validate_viewport(size)?;
                let id = self.create_viewport(name, size, icon)?;
                self.controls.temporary.insert(id);
                id
            }
            _ => {
                return Err(
                    "expected list, current, open NAME or create NAME WIDTHxHEIGHT [mcp|rd]".into(),
                );
            }
        };
        let source = self.desktop.capture_source(id);
        let (fd, output) = self.control.viewport_socket(source)?;
        let generation = self
            .control
            .capture_generation(source)
            .expect("open capture target");
        let [width, height] = self.desktop.views[&id].size;
        Ok(Reply::Descriptor(
            fd,
            format!(
                "{id} {output} {width}x{height} {generation} {}",
                self.desktop.views[&id].name
            ),
        ))
    }

    fn view_in_use(&self, id: usize) -> bool {
        self.controls.seats.iter().any(|s| s.viewport == Some(id))
            || self.controls.pending(id)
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

    pub(super) fn clear_window_focus(&mut self, id: crate::WindowId) -> Result<()> {
        let selected = self.control.selected_seat();
        for index in 0..self.inputs.len() {
            if self.inputs[index].window == Some(id) {
                self.inputs[index].window = None;
                self.control.select_seat(index);
                self.refresh_focus();
                self.update(crate::Event::FocusLost)?;
            }
        }
        self.control.select_seat(selected);
        Ok(())
    }

    pub(super) fn refresh_all_focus(&mut self) {
        for index in 0..self.inputs.len() {
            if index == 0 || self.controls.seats[index].viewport.is_some() {
                self.control.select_seat(index);
                self.refresh_focus();
            }
        }
        self.control.select_seat(0);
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
                let top = self.desktop.windows.get(&self.inputs[index].window?)?;
                let root = top.wl_surface();
                self.desktop
                    .surfaces
                    .contains_key(root)
                    .then(|| root.clone())
            });
        self.set_focus(target);
    }

    pub(super) fn seat_viewport(&self, index: usize) -> usize {
        if index == 0 {
            self.desktop.active
        } else {
            self.controls.seats[index]
                .viewport
                .expect("input requires an assigned viewport")
        }
    }

    pub(crate) fn input_target(&self) -> (usize, [f64; 2]) {
        self.seat_target(self.control.selected_seat())
    }

    fn seat_target(&self, index: usize) -> (usize, [f64; 2]) {
        let pointer = if index == 0 {
            self.desktop.pointer
        } else {
            self.controls.seats[index].pointer
        };
        (self.seat_viewport(index), pointer)
    }

    pub(super) fn draw_lock(&self, output: usize) -> DrawList {
        let id = self.desktop.outputs[output].viewport;
        let pointers = self.physical_seats.iter().copied().filter_map(|index| {
            let (viewport, pointer) = self.seat_target(index);
            (viewport == id).then_some(pointer)
        });
        self.desktop
            .draw_lock(self.control.lock_surface(output), pointers)
    }

    pub(crate) fn set_pointer(&mut self, position: [f64; 2]) {
        let index = self.control.selected_seat();
        let pointer = if index == 0 {
            &mut self.desktop.pointer
        } else {
            &mut self.controls.seats[index].pointer
        };
        if *pointer != position {
            self.desktop.dirty |= Damage::CURSOR;
        }
        *pointer = position;
    }

    pub(crate) fn render_layout(&self, id: usize, now: Instant) -> Layout {
        self.wm
            .layout(&self.desktop.view_for(&self.control, id), now)
    }

    pub(super) fn sync_decorations(&mut self, now: Instant) {
        // The selected Seat belongs to the current input dispatch. A frame
        // can be scheduled later, after that selection has been restored.
        let others = self
            .controls
            .seats
            .iter()
            .enumerate()
            .skip(1)
            .filter_map(|(index, seat)| seat.viewport.map(|v| (index, v)));
        let focused: Vec<_> = std::iter::once((0, self.desktop.active))
            .chain(others)
            .filter_map(|(index, viewport)| {
                let root = self.control.keyboard_focus_for(index)?;
                Some((viewport, self.desktop.id(&root)?))
            })
            .collect();
        self.wm.sync_decorations(&focused, now);
    }

    pub(super) fn update_cursor_motions(&mut self, now: Instant) {
        CursorMotion::update(
            &mut self.inputs[0].cursor_motion,
            self.desktop.active,
            self.desktop.pointer,
            now,
        );
        for (seat, input) in self.controls.seats.iter().zip(&mut self.inputs).skip(1) {
            if let Some(id) = seat.viewport {
                CursorMotion::update(&mut input.cursor_motion, id, seat.pointer, now);
            } else {
                input.cursor_motion = None;
            }
        }
    }

    pub(super) fn draw_viewport(
        &self,
        layout: &Layout,
        id: usize,
        cursor: bool,
        now: Instant,
    ) -> Result<DrawList> {
        let mut moving = false;
        let camera_for = |source| {
            self.wm.render_camera(
                source,
                now,
                layout.render_camera,
                self.desktop.views[&id].size,
            )
        };
        let cursors =
            cursor.then(|| self.cursors(id, layout.render_camera, now, camera_for, &mut moving));
        let mut list = self
            .desktop
            .draw_viewport(layout, id, cursors, camera_for)?;
        list.next_frame |= layout.next_frame;
        list.cursor_animation = moving;
        Ok(list)
    }

    fn cursors<'a>(
        &'a self,
        id: usize,
        camera: Camera,
        now: Instant,
        camera_for: impl Fn(usize) -> (Camera, bool),
        next_frame: &'a mut bool,
    ) -> impl Iterator<Item = Cursor<'a>> {
        let desktop = &self.desktop;
        let size = desktop.views[&id].size;
        let locked = self.control.locked();
        let seats = &self.controls.seats;
        let primary = (
            desktop.active,
            desktop.pointer,
            &desktop.cursor,
            seats.first().and_then(|s| s.tag.as_ref()),
            self.inputs[0].cursor_motion,
        );
        let others = seats
            .iter()
            .zip(&self.inputs)
            .skip(1)
            .filter_map(|(s, input)| {
                Some((
                    s.viewport?,
                    s.pointer,
                    &s.cursor,
                    s.tag.as_ref(),
                    input.cursor_motion,
                ))
            });
        // A shared viewport has one image. Give its first seat (seat0 first)
        // the black pointer, independent of the most recent input event.
        let sources = std::iter::once(primary).chain(others).enumerate();
        let mut local = sources
            .clone()
            .filter_map(|(i, (source, ..))| (source == id).then_some(i));
        let own = local.next();
        let shared = local.next().is_some();
        sources.filter_map(move |(i, (source_id, pointer, image, tag, motion))| {
            if (locked && desktop.output_for(source_id).is_some())
                || matches!(image, CursorImageStatus::Hidden)
            {
                return None;
            }
            let position = if source_id == id {
                // Keep each pointer fixed while its own camera is animating.
                pointer
            } else {
                let (source, moving) = camera_for(source_id);
                let (projected, changing) = motion
                    .expect("damage processing samples assigned pointers before drawing")
                    .project(now, source, camera, size);
                *next_frame |= moving || changing;
                if (0..2).any(|i| !(0.0..f64::from(size[i])).contains(&projected[i])) {
                    return None;
                }
                projected
            };
            Some(Cursor {
                position,
                image,
                sprites: if Some(i) == own {
                    &desktop.local_cursors
                } else {
                    &desktop.views[&source_id].style.cursors
                },
                tag: tag.filter(|_| shared || source_id != id),
            })
        })
    }

    fn request(&mut self, index: usize, line: &str, answer: Answer) -> Result<()> {
        if line.is_empty() {
            self.controls.seats[index].connected = false;
        }
        let seat = &self.controls.seats[index];
        let pooled = self.controls.pool_start.is_some_and(|start| index >= start);
        if pooled && seat.owner.is_none() && !line.is_empty() {
            let name = line.strip_prefix("claim ").unwrap_or("");
            let reply = if name == "seat0"
                || !valid_name(name)
                || self
                    .controls
                    .seats
                    .iter()
                    .any(|s| s.name == name || s.owner.as_deref() == Some(name))
            {
                "ERR expected claim NAME with a unique name".into()
            } else {
                self.connect_input_method(index);
                let seat = &mut self.controls.seats[index];
                seat.owner = Some(name.into());
                format!("OK {}", seat.name)
            };
            let _ = answer.send(Reply::Line(reply));
            return Ok(());
        }
        if line == "capture" || line.starts_with("capture ") {
            let id = match line.strip_prefix("capture ") {
                Some(name) => self.desktop.viewport_id(name),
                None if index == 0 => Some(self.desktop.active),
                None => seat.viewport,
            };
            let output = id.and_then(|id| self.desktop.output_for(id));
            if output.is_some() && self.control.locked() {
                let _ = answer.send(Reply::Line("ERR session locked".into()));
            } else if output.is_some_and(|i| !self.desktop.outputs[i].connected) {
                let _ = answer.send(Reply::Line("ERR output disconnected".into()));
            } else if let Some(id) = id {
                self.controls.pending.push_back((id, answer));
            } else {
                let _ = answer.send(Reply::Line("ERR unknown or unassigned viewport".into()));
            }
            return Ok(());
        }
        let old = seat.viewport;
        self.control.select_seat(index);
        let result = self.command(index, line);
        let viewport = self.controls.seats[index].viewport;
        if line.is_empty() || viewport != old {
            let returned = pooled && line.is_empty();
            let change = if !line.is_empty() && viewport.is_some() {
                RouteChange::Viewport
            } else if returned {
                RouteChange::ReturnSeat
            } else {
                RouteChange::Reset
            };
            self.end_route(index, change);
        }
        self.control.select_seat(0);
        let reply = match result {
            Ok(response) => format!("OK {response}"),
            Err(e) => format!("ERR {e}"),
        };
        let _ = answer.send(Reply::Line(reply));
        self.drain_wayland()
    }

    fn release_seat(&mut self, index: usize) -> Result<()> {
        let time = Clock::<Monotonic>::new().now().as_millis();
        if index != 0 {
            self.inputs[index].window = None;
            if self.input_locked() {
                self.control.focus(None);
            } else {
                self.set_focus(None);
            }
        }
        self.cancel_input(index, time)?;
        let seat = &mut self.controls.seats[index];
        if index != 0 && seat.owner.take().is_some() {
            self.control.pointer_motion(seat.pointer, None, time, None);
            seat.pointer = self.desktop.pointer;
            seat.cursor = CursorImageStatus::default_named();
            self.assign_viewport(index, None)?;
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
        self.desktop.dirty |= Damage::WM;
    }

    fn command(&mut self, index: usize, line: &str) -> Result<String> {
        let now = Clock::<Monotonic>::new().now();
        let time = now.as_millis();
        let (target, command) = if let Some(header) = line.strip_prefix("target ") {
            let mut fields = header.splitn(3, ' ');
            let id = fields.next().ok_or("missing viewport ID")?.parse()?;
            let generation = fields.next().ok_or("missing capture generation")?.parse()?;
            (
                Some((id, generation)),
                fields.next().ok_or("missing input command")?,
            )
        } else {
            (None, line)
        };
        let mut args = command.split_ascii_whitespace();
        let op = args.next().unwrap_or("");
        if let Some((id, generation)) = target {
            let assigned = match op {
                "attach" => args
                    .clone()
                    .next()
                    .and_then(|name| self.desktop.viewport_id(name)),
                "key" | "button" | "move" | "motion" | "scroll" | "info" | "view" | "pan"
                | "zoom" | "viewports" | "windows" | "wmc" | "text" => {
                    self.controls.seats[index].viewport
                }
                _ => return Err("expected attach or input".into()),
            };
            if index == 0
                || assigned != Some(id)
                || self
                    .control
                    .capture_generation(self.desktop.capture_source(id))
                    != Some(generation)
            {
                return Err("viewport changed or unavailable".into());
            }
        }
        if op == "text" {
            if target.is_none() || self.input_locked() {
                return Err("text requires an unlocked target".into());
            }
            let text: String = serde_json::from_str(command[op.len()..].trim_start())
                .map_err(|_| "invalid text payload")?;
            if !control::valid_text(&text) {
                return Err("expected 1–4000 UTF-8 bytes without NUL".into());
            }
            self.control.commit_text(text)?;
            return Ok(String::new());
        }
        let args: Vec<_> = args.collect();
        let primary = index == 0;
        let locked = self.input_locked();
        let seat = &mut self.controls.seats[index];
        match (op, args.as_slice()) {
            ("list", []) => return Ok(self.view_names()),
            ("destroy", [name]) if !primary => {
                let id = self.desktop.viewport_id(name).ok_or("unknown viewport")?;
                if self.desktop.output_for(id).is_some() {
                    return Err("cannot destroy a display output".into());
                }
                if self.view_in_use(id) {
                    return Err("viewport still in use".into());
                }
                self.destroy_viewport(id);
            }
            ("create", [name]) if !primary => {
                if !valid_name(name) || self.desktop.viewport_id(name).is_some() {
                    return Err("expected a unique viewport NAME".into());
                }
                let id = self.create_viewport(name, self.desktop.size, ViewportIcon::Virtual)?;
                return Ok(id.to_string());
            }
            ("attach", [_]) | ("detach", []) if !primary => {
                if !self.inputs[index].idle()
                    || self.control.pointer_is_grabbed()
                    || self.control.keyboard_is_grabbed()
                {
                    return Err("cannot reassign while input is held or grabbed".into());
                }
                let target = args
                    .first()
                    .map(|name| self.desktop.viewport_id(name).ok_or("unknown viewport"))
                    .transpose()?;
                if target.is_some_and(|id| {
                    self.control.locked() && self.desktop.output_for(id).is_some()
                }) {
                    return Err("session locked".into());
                }
                if target == seat.viewport {
                    return Ok(String::new());
                }
                if target.is_none() {
                    self.inputs[index].window = None;
                    self.set_focus(None);
                }
                self.assign_viewport(index, target)?;
                let seat = &mut self.controls.seats[index];
                self.control.pointer_motion(seat.pointer, None, time, None);
                if let Some(id) = target {
                    seat.pointer = self.desktop.views[&id].size.map(|n| f64::from(n) / 2.);
                    self.repoint(time)?;
                    self.refresh_focus();
                }
            }
            ("", []) => self.release_seat(index)?,
            _ if locked => return Err("session locked".into()),
            _ if seat.viewport.is_none() => return Err("seat has no viewport".into()),
            ("info", []) => {
                let (id, [x, y]) = self.input_target();
                let [width, height] = self.desktop.views[&id].size;
                let camera = self.wm.camera(id);
                let [left, bottom] = self.wm.viewport(id).origin();
                let focus = self
                    .desktop
                    .view_for(&self.control, id)
                    .focused_window
                    .map_or(0, |w| w.get());
                return Ok(format!(
                    "{width} {height} {x} {y} {left} {bottom} {} {focus}",
                    camera.scale
                ));
            }
            ("viewports", []) if !primary => return Ok(serde_json::to_string(&self.viewports())?),
            ("windows", []) | ("wmc", _) if !primary => {
                let id = self.input_target().0;
                let view = self.desktop.view_for(&self.control, id);
                if op == "windows" {
                    return Ok(serde_json::to_string(&self.wm.window_list(&view))?);
                }
                let plan = self.execute_command(
                    &self.wm.management_state(&view),
                    command.trim_start()[op.len()..].trim_start(),
                    None,
                )?;
                return Ok(serde_json::to_string(&control::WmcResult::from(plan))?);
            }
            ("view" | "pan", [_, _]) | ("zoom", [_]) if !primary => {
                let viewport = seat.viewport.ok_or("seat has no viewport")?;
                if op == "zoom" {
                    let scale = args[0].parse()?;
                    if !(0.05..=20.).contains(&scale) {
                        return Err("zoom must be between 0.05 and 20".into());
                    }
                    self.wm.zoom_viewport(viewport, scale);
                } else {
                    let xy = [args[0].parse()?, args[1].parse()?];
                    let current = self.wm.viewport(viewport);
                    let rect = if op == "pan" {
                        current.translated(xy)
                    } else {
                        axial_management::Rect::new(xy, current.size())
                    }
                    .ok_or("viewport outside World")?;
                    self.wm.set_viewport(viewport, rect);
                    self.management.changed = true;
                }
                self.desktop.dirty |= Damage::WM;
                // A shared camera moves the scene under every attached pointer.
                if self.desktop.active == viewport {
                    self.control.select_seat(0);
                    self.repoint(time)?;
                }
                self.repoint_agents(viewport, time)?;
            }
            ("move" | "motion", [x, y]) => {
                let (id, [px, py]) = self.input_target();
                let (x, y) = (x.parse::<f64>()?, y.parse::<f64>()?);
                let (pos, delta) = if op == "motion" {
                    if !(x.abs() <= i32::MAX as f64 && y.abs() <= i32::MAX as f64) {
                        return Err("invalid pointer delta".into());
                    }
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
            ("button", [code, state]) => {
                let code = code.parse()?;
                if !(0x110..=0x11f).contains(&code) {
                    return Err("expected an evdev mouse button".into());
                }
                let pressed = change(self.inputs[index].button_down(code), state)?;
                self.button(code, pressed, time)?;
            }
            ("key", [code, state]) => {
                let evdev: u32 = code.parse()?;
                if !(1..=767).contains(&evdev) {
                    return Err("expected an evdev key".into());
                }
                let code = evdev + 8;
                let state = if change(self.inputs[index].key_down(code), state)? {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                self.key(code.into(), state, time)?;
            }
            ("scroll", [x, y]) => {
                let delta = [x.parse::<i32>()?, y.parse::<i32>()?];
                let mut frame = AxisFrame::new(time).source(AxisSource::Wheel);
                for (axis, d) in [Axis::Horizontal, Axis::Vertical].into_iter().zip(delta) {
                    if d != 0 {
                        if !(-1000..=1000).contains(&d) {
                            return Err("scroll exceeds 1000 steps".into());
                        }
                        frame = frame.value(axis, f64::from(d) * 15.).v120(axis, d * 120);
                    }
                }
                self.axis(delta.map(|n| f64::from(n) * 15.), frame, time)?;
            }
            _ => return Err("invalid command or arguments".into()),
        }
        Ok(String::new())
    }

    pub(super) fn repoint_agents(&mut self, viewport: usize, time: u32) -> Result<()> {
        let size = self.desktop.views[&viewport].size;
        for index in 1..self.controls.seats.len() {
            let seat = &mut self.controls.seats[index];
            if seat.viewport == Some(viewport) {
                seat.pointer = [0, 1].map(|i| seat.pointer[i].min(f64::from(size[i]).next_down()));
                self.control.select_seat(index);
                let result = self.repoint(time);
                self.control.select_seat(0);
                result?;
            }
        }
        Ok(())
    }
}

fn change(held: bool, state: &str) -> Result<bool> {
    match state {
        "down" if !held => Ok(true),
        "up" if held => Ok(false),
        _ => Err("invalid or unpaired input transition".into()),
    }
}

fn serve(
    stream: UnixStream,
    index: Option<usize>,
    readonly: bool,
    tx: &channel::Sender<Request>,
) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut stream = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if stream
            .by_ref()
            .take(control::LINE_LIMIT as u64)
            .read_line(&mut line)?
            == 0
        {
            return Ok(());
        }
        if !line.ends_with('\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let line = line.trim();
        // Available on every endpoint, including read-only and unclaimed seats.
        if line == "api" {
            writeln!(stream.get_mut(), "OK {}", control::VERSION)?;
            continue;
        }
        if line.is_empty() || (readonly && !matches!(line, "capture" | "info")) {
            writeln!(stream.get_mut(), "ERR command unavailable")?;
            continue;
        }
        let (answer, rx) = mpsc::channel();
        if tx.send((index, line.into(), answer)).is_err() {
            return Ok(());
        }
        match rx.recv() {
            Ok(Reply::Line(result)) => writeln!(stream.get_mut(), "{result}")?,
            Ok(Reply::Descriptor(fd, metadata)) => {
                sendmsg::<()>(
                    stream.get_ref().as_raw_fd(),
                    &[io::IoSlice::new(b"F")],
                    &[ControlMessage::ScmRights(&[fd.as_raw_fd()])],
                    MsgFlags::MSG_NOSIGNAL,
                    None,
                )?;
                writeln!(stream.get_mut(), "{metadata}")?;
            }
            Ok(Reply::Frame([width, height], frame)) => {
                writeln!(
                    stream.get_mut(),
                    "BGRA8 {width} {height} {}",
                    frame.frame_id
                )?;
                stream.get_mut().write_all(&frame.pixels)?;
            }
            Err(_) => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Controls;
    use nix::{
        errno::Errno,
        fcntl::{FcntlArg, OFlag, fcntl},
        unistd::read,
    };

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
        let mut next = ["Desk", "New", "Guest", "Fourth"].map(|name| crate::PhysicalSeat {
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
        let mut controls = Controls::default();
        controls.set_mcp(true);
        let first = controls.mcp_session()?;
        let second = controls.mcp_session()?;
        fcntl(&first, FcntlArg::F_SETFL(OFlag::O_NONBLOCK))?;
        controls.set_mcp(true);
        assert_eq!(read(&first, &mut [0]), Err(Errno::EAGAIN));
        controls.set_mcp(false);
        assert!(controls.mcp_session().is_err());
        controls.set_mcp(true);
        let _new = controls.mcp_session()?;
        assert_eq!(read(&first, &mut [0]), Ok(0));
        assert_eq!(read(&second, &mut [0]), Ok(0));
        Ok(())
    }
}
