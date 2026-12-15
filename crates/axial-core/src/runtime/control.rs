//! Opt-in local endpoints. One connection and one outstanding request per seat.
//! Socket reads and slow consumers never block Wayland or the renderer.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{fs::MetadataExt, net::UnixStream},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use axial_renderer::{FrameReadback, StreamBuffer, StreamDescriptor};
use calloop::{EventLoop, Interest, Mode, PostAction, channel, generic::Generic};
use nix::sys::socket::{ControlMessage, MsgFlags, sendmsg};
use smithay::{
    backend::input::{Axis, AxisSource, KeyState},
    input::pointer::{AxisFrame, CursorImageStatus, RelativeMotionEvent},
    reexports::wayland_server::ListeningSocket,
    utils::{Clock, Monotonic},
};
use std::{os::fd::AsRawFd, rc::Rc};

use super::{KeyboardConfig, Runtime, WindowManager, WlSurface};
use crate::{Camera, Layout, LayoutItem, Result};

enum Reply {
    Buffer(StreamDescriptor),
    Line(String),
    Frame([u32; 2], FrameReadback),
}
type Answer = mpsc::Sender<Reply>;
type Request = (usize, String, Answer);

struct Agent {
    name: String,
    owner: Option<String>,
    viewport: Option<usize>,
    pointer: [f64; 2],
    cursor: CursorImageStatus,
    focus: Option<WlSurface>,
    keys: HashSet<u32>,
    buttons: HashSet<u32>,
}

#[derive(Default)]
pub(super) struct Controls {
    seats: Vec<Agent>,
    pool_start: Option<usize>,
    temporary: HashSet<usize>,
    pending: VecDeque<(usize, Answer, Option<Rc<StreamBuffer>>)>,
    stream_slots: HashMap<(usize, usize), Rc<StreamBuffer>>,
    stream_reply: Option<Answer>,
    submitted: HashMap<usize, ([u32; 2], Answer)>,
}

impl Controls {
    pub fn pending(&self, id: usize) -> bool {
        self.pending.iter().any(|(i, ..)| *i == id)
    }

    pub fn begin_stream(&mut self, viewport: usize) -> Option<Rc<StreamBuffer>> {
        let at = self.pending.iter().position(|(id, ..)| *id == viewport)?;
        self.pending[at].2.as_ref()?;
        let (_, sender, slot) = self.pending.remove(at)?;
        self.stream_reply = Some(sender);
        slot
    }

    pub fn finish_stream(&mut self, result: std::result::Result<(), String>) {
        if let Some(answer) = self.stream_reply.take() {
            let _ = answer.send(Reply::Line(match result {
                Ok(()) => "OK ready".into(),
                Err(e) => format!("ERR {e}"),
            }));
        }
    }

    pub fn begin_capture(&mut self, viewport: usize, output: usize, size: [u32; 2]) -> bool {
        let Some(at) = self.pending.iter().position(|(id, ..)| *id == viewport) else {
            return false;
        };
        let (_, sender, slot) = self.pending.remove(at).unwrap();
        debug_assert!(slot.is_none());
        self.submitted.insert(output, (size, sender));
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
        let Some((size, sender)) = self.submitted.remove(&output) else {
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
            if agent.focus.as_ref() == Some(surface) {
                agent.focus = None;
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
        if primary_input && (!headless || capture) {
            return Err(
                "--agent seat0 requires --headless and already includes capture, omit --capture"
                    .into(),
            );
        }
        let mut unique = HashSet::new();
        for name in names {
            if (reserved > 0 && (name == "pool" || name.starts_with("reserved-")))
                || name.is_empty()
                || name.len() > 32
                || !unique.insert(name)
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(format!("invalid or duplicate agent seat {name:?}").into());
            }
        }
        let handle = event_loop.handle();
        let (tx, rx) = channel::channel::<Request>();
        handle.insert_source(rx, |msg, _, rt| {
            if let channel::Event::Msg((index, line, answer)) = msg {
                rt.process(|rt| rt.request(index, &line, answer));
            }
        })?;
        let secondary = names
            .iter()
            .map(String::as_str)
            .filter(|&name| name != "seat0");
        let pool_start = 1 + secondary.clone().count();
        self.controls.pool_start = (reserved > 0).then_some(pool_start);
        let fixed = std::iter::once("seat0").chain(secondary).map(String::from);
        let pool = (1..=reserved).map(|n| format!("reserved-{n}"));
        for (index, name) in fixed.chain(pool).enumerate() {
            let pooled = index >= pool_start && reserved > 0;
            let viewport = if index == 0 || pooled {
                (index == 0).then_some(0)
            } else {
                if self.desktop.viewport_id(&name).is_some() {
                    return Err(format!("agent name conflicts with viewport {name:?}").into());
                }
                let id = self.desktop.add_viewport(
                    &self.renderer,
                    name.clone(),
                    self.desktop.size,
                    Camera::default(),
                )?;
                self.control
                    .publish_viewport(id, &name, self.desktop.views[&id].size);
                Some(id)
            };
            self.controls.seats.push(Agent {
                name: name.clone(),
                owner: None,
                viewport,
                pointer: self.desktop.pointer,
                cursor: CursorImageStatus::default_named(),
                focus: None,
                keys: HashSet::new(),
                buttons: HashSet::new(),
            });
            if index != 0 {
                self.control.add_seat(&name, keyboard)?;
                if index > pool_start {
                    continue;
                }
            } else if !capture && !primary_input {
                continue;
            }
            let readonly = index == 0 && !primary_input;
            let pooled = index == pool_start;
            let name = if pooled { "pool" } else { &name };
            let socket = format!("axial-{name}.sock");
            let listener = ListeningSocket::bind(&socket)?;
            eprintln!("Axial {name} socket {socket}");
            let count = if pooled { reserved } else { 1 };
            let active: Vec<_> = (0..count).map(|_| Arc::new(())).collect();
            let tx = tx.clone();
            handle.insert_source(
                Generic::new(listener, Interest::READ, Mode::Level),
                move |_, listener, _| {
                    if let Some(stream) = listener.accept()?
                        && let Some(slot) = active.iter().position(|a| Arc::strong_count(a) == 1)
                    {
                        let guard = active[slot].clone();
                        let index = index + slot;
                        let tx = tx.clone();
                        std::thread::Builder::new()
                            .name(format!("axial-control-{index}"))
                            .spawn(move || {
                                let _guard = guard;
                                if let Err(err) = serve(stream, index, readonly, &tx) {
                                    eprintln!("axial: control connection: {err}");
                                }
                                // The channel preserves order across disconnect and reconnect.
                                let _ = tx.send((index, String::new(), mpsc::channel().0));
                            })?;
                    }
                    Ok(PostAction::Continue)
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn activate_agent(&mut self, name: &str, surface: WlSurface) {
        if let Some(agent) = self
            .controls
            .seats
            .iter_mut()
            .find(|a| a.name == name && a.viewport.is_some())
            && self.desktop.surfaces.contains_key(&surface)
        {
            agent.focus = Some(surface);
            self.refresh_agent_focus();
        }
    }

    pub(super) fn refresh_agent_focus(&mut self) {
        for (index, agent) in self.controls.seats.iter_mut().enumerate().skip(1) {
            let Some(id) = agent.viewport else { continue };
            let view = &self.desktop.views[&id];
            self.control.select_seat(index);
            if !self.control.keyboard_is_grabbed() {
                agent.focus = agent.focus.take().filter(|root| {
                    self.desktop.surfaces.contains_key(root)
                        && (self.desktop.id(root).is_some() || view.focusable_layer(root))
                });
                self.control
                    .focus(view.exclusive_layer().or_else(|| agent.focus.clone()));
            }
        }
        self.control.select_seat(0);
    }

    fn layout_for(&self, index: usize, now: Instant) -> Layout {
        let agent = &self.controls.seats[index];
        let id = agent
            .viewport
            .expect("layout requires an assigned viewport");
        let mut desktop = self.desktop.view_for(&self.control, id);
        if index != 0 {
            desktop.pointer_position = agent.pointer;
        }
        self.wm.layout(&desktop, now)
    }

    pub(super) fn cursors(
        &self,
        id: usize,
        camera: Camera,
    ) -> impl Iterator<Item = ([f64; 2], &CursorImageStatus)> {
        let desktop = &self.desktop;
        let size = desktop.views[&id].size;
        let primary = (desktop.active, desktop.pointer, &desktop.cursor);
        let others = self
            .controls
            .seats
            .iter()
            .skip(1)
            .filter_map(|seat| Some((seat.viewport?, seat.pointer, &seat.cursor)));
        std::iter::once(primary)
            .chain(others)
            .filter_map(move |(source_id, pointer, cursor)| {
                // Keep the owning pointer fixed even while its camera is animating.
                if source_id == id {
                    return Some((pointer, cursor));
                }
                let source = desktop.views[&source_id].camera;
                let origin = camera.screen_position(source.origin, source.fractional_offset);
                let position = [0, 1].map(|i| origin[i] + pointer[i] * camera.scale / source.scale);
                (0..2)
                    .all(|i| (0.0..f64::from(size[i])).contains(&position[i]))
                    .then_some((position, cursor))
            })
    }

    fn request(&mut self, index: usize, line: &str, answer: Answer) -> Result<()> {
        let seat = &self.controls.seats[index];
        if self.controls.pool_start.is_some_and(|start| index >= start)
            && seat.owner.is_none()
            && !line.is_empty()
        {
            let session = line.strip_prefix("session ");
            let claim = line.strip_prefix("claim ");
            let (name, size) = if let Some(args) = session {
                let mut words = args.split_ascii_whitespace();
                let name = words.next().unwrap_or("");
                let size = words.next().map(axial_rd_protocol::resolution).transpose();
                let exact = words.next().is_none();
                match (size, exact) {
                    (Ok(size), true) => (name, size.map(|(w, h)| [w, h])),
                    _ => ("", None),
                }
            } else {
                (claim.unwrap_or(""), None)
            };
            let reply = if (session.is_some() && self.desktop.viewport_id(name).is_some())
                || name.is_empty()
                || name.len() > 32
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                || self
                    .controls
                    .seats
                    .iter()
                    .any(|s| s.name == name || s.owner.as_deref() == Some(name))
            {
                "ERR expected claim NAME or session NAME [WIDTHxHEIGHT] with a unique name".into()
            } else {
                if session.is_some() {
                    let id = match self.desktop.add_viewport(
                        &self.renderer,
                        name.into(),
                        size.unwrap_or(self.desktop.size),
                        Camera::default(),
                    ) {
                        Ok(id) => id,
                        Err(e) => {
                            let _ = answer.send(Reply::Line(format!("ERR {e}")));
                            return Ok(());
                        }
                    };
                    self.control
                        .publish_viewport(id, name, self.desktop.views[&id].size);
                    self.controls.temporary.insert(id);
                    self.controls.seats[index].viewport = Some(id);
                    self.controls.seats[index].pointer =
                        size.unwrap_or(self.desktop.size).map(|n| f64::from(n) / 2.);
                    self.control.select_seat(index);
                    let result = self.repoint(index, Clock::<Monotonic>::new().now().as_millis());
                    self.control.select_seat(0);
                    result?;
                }
                let seat = &mut self.controls.seats[index];
                seat.owner = Some(name.into());
                format!("OK {}", seat.name)
            };
            let _ = answer.send(Reply::Line(reply));
            return Ok(());
        }
        if let Some((op @ ("gpu-buffer" | "gpu-capture"), value)) = line.split_once(' ') {
            // Only the session owner can export its own offscreen viewport.
            let reply = match (seat.viewport, value.parse::<usize>()) {
                (Some(id), Ok(slot @ 0..=1))
                    if self.controls.temporary.contains(&id)
                        && seat.owner.as_deref() == Some(&self.desktop.views[&id].name) =>
                {
                    let key = (id, slot);
                    if op == "gpu-buffer" {
                        match self.renderer.stream_buffer(self.desktop.views[&id].size) {
                            Ok((buffer, descriptor)) => {
                                self.controls.stream_slots.insert(key, Rc::new(buffer));
                                Reply::Buffer(descriptor)
                            }
                            Err(e) if axial_renderer::is_device_lost(e.as_ref()) => return Err(e),
                            Err(e) => Reply::Line(format!("ERR {e}")),
                        }
                    } else if let Some(buffer) = self.controls.stream_slots.get(&key) {
                        self.controls
                            .pending
                            .push_back((id, answer, Some(buffer.clone())));
                        return Ok(());
                    } else {
                        Reply::Line("ERR unallocated GPU slot".into())
                    }
                }
                _ => Reply::Line("ERR invalid GPU session or slot".into()),
            };
            let _ = answer.send(reply);
            return Ok(());
        }
        if line == "capture" || line.starts_with("capture ") {
            let id = match line.strip_prefix("capture ") {
                Some(name) => self.desktop.viewport_id(name),
                None => seat.viewport,
            };
            if let Some(id) = id {
                self.controls.pending.push_back((id, answer, None));
            } else {
                let _ = answer.send(Reply::Line("ERR unknown or unassigned viewport".into()));
            }
            return Ok(());
        }
        let old = seat.viewport;
        self.control.select_seat(index);
        let result = self.command(index, line);
        if line.is_empty() || self.controls.seats[index].viewport != old {
            self.control.reset_activation();
        }
        self.control.select_seat(0);
        if let Some(id) = old
            && self.controls.seats[index].viewport != old
            && self.controls.temporary.contains(&id)
            && !self.controls.seats.iter().any(|s| s.viewport == old)
        {
            self.destroy_viewport(id);
        }
        let reply = match result {
            Ok(response) => format!("OK {response}"),
            Err(e) => format!("ERR {e}"),
        };
        let _ = answer.send(Reply::Line(reply));
        self.drain_wayland()
    }

    fn destroy_viewport(&mut self, id: usize) {
        self.controls.temporary.remove(&id);
        self.control.unpublish_viewport(id);
        self.desktop.views.remove(&id);
        self.desktop.dirty = true;
        // Already submitted GPU work retains its original reply and textures.
        self.controls
            .stream_slots
            .retain(|(view, _), _| *view != id);
        self.controls.pending.retain(|(target, answer, _)| {
            if *target == id {
                let _ = answer.send(Reply::Line("ERR viewport destroyed".into()));
            }
            *target != id
        });
    }

    fn command(&mut self, index: usize, line: &str) -> Result<String> {
        let now = Clock::<Monotonic>::new().now();
        let time = now.as_millis();
        let mut args = line.split_ascii_whitespace();
        let op = args.next().unwrap_or("");
        let args: Vec<_> = args.collect();
        let primary = index == 0;
        let seat = &mut self.controls.seats[index];
        match (op, args.as_slice()) {
            ("list", []) => {
                return Ok(self
                    .desktop
                    .views
                    .values()
                    .map(|v| v.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" "));
            }
            ("destroy", [name]) if !primary => {
                let id = self.desktop.viewport_id(name).ok_or("unknown viewport")?;
                if self.desktop.output_for(id).is_some() {
                    return Err("cannot destroy a display output".into());
                }
                if self.controls.seats.iter().any(|s| s.viewport == Some(id)) {
                    return Err("detach all seats before destroying the viewport".into());
                }
                self.destroy_viewport(id);
            }
            ("create", [name]) if !primary => {
                if name.is_empty()
                    || name.len() > 32
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                    || self.desktop.viewport_id(name).is_some()
                {
                    return Err("expected a unique viewport NAME".into());
                }
                let id = self.desktop.add_viewport(
                    &self.renderer,
                    (*name).into(),
                    self.desktop.size,
                    Camera::default(),
                )?;
                self.control
                    .publish_viewport(id, name, self.desktop.views[&id].size);
                return Ok(id.to_string());
            }
            ("attach", [_]) | ("detach", []) if !primary => {
                if !seat.buttons.is_empty()
                    || !seat.keys.is_empty()
                    || self.control.pointer_is_grabbed()
                    || self.control.keyboard_is_grabbed()
                {
                    return Err("cannot reassign while input is held or grabbed".into());
                }
                let target = args
                    .first()
                    .map(|name| self.desktop.viewport_id(name).ok_or("unknown viewport"))
                    .transpose()?;
                if target == seat.viewport {
                    return Ok(String::new());
                }
                seat.viewport = target;
                seat.focus = None;
                self.control
                    .focus(target.and_then(|id| self.desktop.views[&id].exclusive_layer()));
                self.control.pointer_motion(seat.pointer, None, time);
                self.desktop.dirty = true;
                if let Some(id) = target {
                    seat.pointer = self.desktop.views[&id].size.map(|n| f64::from(n) / 2.);
                    self.repoint(index, time)?;
                }
            }
            ("", []) => {
                for button in std::mem::take(&mut seat.buttons) {
                    if primary {
                        self.button(button, false, time)?;
                    } else {
                        self.control.pointer_button(button, false, time);
                    }
                }
                for key in std::mem::take(&mut self.controls.seats[index].keys) {
                    if primary {
                        self.key(key.into(), KeyState::Released, time)?;
                    } else {
                        self.control
                            .keyboard_input(key.into(), KeyState::Released, time, true);
                    }
                }
                if !primary {
                    self.controls.seats[index].focus = None;
                    self.control.focus(None);
                    let seat = &mut self.controls.seats[index];
                    if seat.owner.take().is_some() {
                        self.desktop.dirty |= seat.viewport.is_some();
                        seat.viewport = None;
                        seat.pointer = self.desktop.pointer;
                        seat.cursor = CursorImageStatus::default_named();
                        self.control.pointer_motion(seat.pointer, None, time);
                    }
                }
            }
            _ if seat.viewport.is_none() => return Err("seat has no viewport".into()),
            ("info", []) => {
                let id = seat.viewport.unwrap();
                let [width, height] = self.desktop.views[&id].size;
                let [x, y] = if primary {
                    self.desktop.pointer
                } else {
                    seat.pointer
                };
                let camera = self.layout_for(index, Instant::now()).camera;
                let [left, top] = camera.origin;
                let focus = self
                    .desktop
                    .view_for(&self.control, id)
                    .focused_window
                    .map_or(0, |w| w.get());
                return Ok(format!(
                    "{width} {height} {x} {y} {left} {top} {} {focus}",
                    camera.scale
                ));
            }
            ("windows", []) => {
                let layout = self.layout_for(index, Instant::now());
                let mut result = Vec::new();
                let desktop = self.desktop.view(&self.control);
                for item in layout.items {
                    if let LayoutItem::Window(w) = item
                        && w.accepts_input
                        && let Some(size) = desktop.window(w.window).and_then(|w| w.size)
                    {
                        let rect = w.target_rect(layout.camera, size);
                        let [x, y, width, height] = w.transition.map_or(rect, |t| t.sample(rect));
                        result.push(format!("{},{x},{y},{width},{height}", w.window.get()));
                    }
                }
                return Ok(result.join(" "));
            }
            ("view", [x, y, scale]) if !primary => {
                let viewport = seat.viewport.ok_or("seat has no viewport")?;
                if self.desktop.output_for(viewport).is_some() {
                    return Err("view changes require a buffer viewport".into());
                }
                let scale = scale.parse()?;
                if !(0.05..=20.).contains(&scale) {
                    return Err("scale outside 0.05..20".into());
                }
                self.desktop.dirty = true;
                self.desktop.views.get_mut(&viewport).unwrap().camera = Camera {
                    origin: [x.parse()?, y.parse()?],
                    scale,
                    fractional_offset: [0.; 2],
                };
                // A shared camera moves the scene under every attached pointer.
                self.repoint_agents(viewport, time)?;
            }
            ("move", [x, y]) => {
                let id = seat.viewport.unwrap();
                let [width, height] = self.desktop.views[&id].size;
                let pos = [x.parse::<f64>()?, y.parse::<f64>()?];
                if !(0. ..f64::from(width)).contains(&pos[0])
                    || !(0. ..f64::from(height)).contains(&pos[1])
                {
                    return Err("pointer outside viewport".into());
                }
                let previous = if primary {
                    self.desktop.pointer
                } else {
                    seat.pointer
                };
                let delta = (pos[0] - previous[0], pos[1] - previous[1]).into();
                let event = RelativeMotionEvent {
                    delta,
                    delta_unaccel: delta,
                    utime: Duration::from(now).as_micros() as u64,
                };
                if primary {
                    self.motion(pos, Some(event), time)?;
                } else {
                    seat.pointer = pos;
                    self.repoint(index, time)?;
                    self.control.pointer_relative_motion(&event);
                }
            }
            ("button", [code, state]) => {
                let code = code.parse()?;
                if !(0x110..=0x11f).contains(&code) {
                    return Err("expected an evdev mouse button".into());
                }
                let pressed = change(&mut seat.buttons, code, state)?;
                if primary {
                    self.button(code, pressed, time)?;
                } else {
                    let hit = self.repoint(index, time)?;
                    let view = &self.desktop.views[&self.controls.seats[index].viewport.unwrap()];
                    if pressed
                        && !self.control.pointer_is_grabbed()
                        && !self.control.keyboard_is_grabbed()
                        && view.exclusive_layer().is_none()
                    {
                        let focus = if let Some(layer) = hit.as_ref().and_then(|h| h.layer.as_ref())
                        {
                            if view.focusable_layer(layer) {
                                self.control.focus(Some(layer.clone()));
                            }
                            self.control.keyboard_focus()
                        } else {
                            let focus = hit
                                .and_then(|h| h.window)
                                .map(|id| self.desktop.toplevel(id))
                                .transpose()?
                                .map(|top| top.wl_surface().clone());
                            self.control.focus(focus.clone());
                            focus
                        };
                        self.controls.seats[index].focus = focus;
                    }
                    self.control.pointer_button(code, pressed, time);
                }
            }
            ("key", [code, state]) => {
                let evdev: u32 = code.parse()?;
                if !(1..=767).contains(&evdev) {
                    return Err("expected an evdev key".into());
                }
                let code = evdev + 8;
                let state = if change(&mut seat.keys, code, state)? {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                if primary {
                    self.key(code.into(), state, time)?;
                } else {
                    self.control.keyboard_input(code.into(), state, time, true);
                }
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
                if primary {
                    self.axis(delta.map(|n| f64::from(n) * 15.), frame, time)?;
                } else {
                    self.repoint(index, time)?;
                    self.control.pointer_axis(frame);
                }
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
                let result = self.repoint(index, time);
                self.control.select_seat(0);
                result?;
            }
        }
        Ok(())
    }

    fn repoint(&mut self, index: usize, time: u32) -> Result<Option<crate::draw::Hit>> {
        let layout = self.layout_for(index, Instant::now());
        let pointer = self.controls.seats[index].pointer;
        let grab = self.control.implicit_grab_surface();
        let viewport = self.controls.seats[index]
            .viewport
            .ok_or("seat has no viewport")?;
        // A seat cursor can be visible on any overlapping physical viewport.
        self.desktop.dirty = true;
        let hit = self
            .desktop
            .hit_on(&layout, grab.as_ref(), pointer, viewport)?;
        self.control.pointer_motion(
            pointer,
            hit.as_ref().map(|h| (h.surface.clone(), h.local)),
            time,
        );
        Ok(hit)
    }
}

fn change(held: &mut HashSet<u32>, code: u32, state: &str) -> Result<bool> {
    match state {
        "down" if held.insert(code) => Ok(true),
        "up" if held.remove(&code) => Ok(false),
        _ => Err("invalid or unpaired input transition".into()),
    }
}

fn serve(
    stream: UnixStream,
    index: usize,
    readonly: bool,
    tx: &channel::Sender<Request>,
) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut stream = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if stream.by_ref().take(256).read_line(&mut line)? == 0 {
            return Ok(());
        }
        if !line.ends_with('\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let line = line.trim();
        if line.is_empty() || (readonly && !matches!(line, "capture" | "info" | "windows")) {
            writeln!(stream.get_mut(), "ERR command unavailable")?;
            continue;
        }
        let (answer, rx) = mpsc::channel();
        if tx.send((index, line.into(), answer)).is_err() {
            return Ok(());
        }
        match rx.recv() {
            Ok(Reply::Line(result)) => writeln!(stream.get_mut(), "{result}")?,
            Ok(Reply::Buffer(desc)) => {
                sendmsg::<()>(
                    stream.get_ref().as_raw_fd(),
                    &[io::IoSlice::new(b"F")],
                    &[ControlMessage::ScmRights(&[desc.fd.as_raw_fd()])],
                    MsgFlags::MSG_NOSIGNAL,
                    None,
                )?;
                writeln!(
                    stream.get_mut(),
                    "{} {} {}",
                    desc.bytes,
                    desc.memory_type,
                    desc.uuid
                )?;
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
