//! Opt-in local endpoints. One connection and one outstanding request per seat.
//! Socket reads and slow consumers never block Wayland or the renderer.
use std::{
    collections::{HashSet, VecDeque},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{fs::MetadataExt, net::UnixStream},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use axial_renderer::FrameReadback;
use calloop::{EventLoop, Interest, Mode, PostAction, channel, generic::Generic};
use smithay::{
    backend::input::{Axis, AxisSource, KeyState},
    input::pointer::{AxisFrame, CursorImageStatus},
    reexports::wayland_server::ListeningSocket,
    utils::{Clock, Monotonic},
};

use super::{KeyboardConfig, Runtime, WindowManager, WlSurface};
use crate::{Camera, Layout, LayoutItem, Result, draw::DrawList};

enum Reply {
    Line(String),
    Frame(FrameReadback),
}
type Answer = mpsc::Sender<Reply>;
type Request = (usize, String, Answer);

struct Agent {
    name: String,
    owner: Option<String>,
    camera: Camera,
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
    primary: Option<Answer>,
    pending: VecDeque<(usize, Answer)>,
    submitted: Option<Answer>,
}

impl Controls {
    pub fn primary_pending(&self) -> bool {
        self.primary.is_some()
    }

    pub fn next_virtual(&self, wl: &axial_wl::WaylandControl, last: usize) -> Option<usize> {
        let count = self.seats.len();
        (last + 1..count).chain(0..=last).find(|&index| {
            if index == 0 {
                return wl.screencopy_cursor(axial_wl::CaptureSource::Physical(0)) == Some(false);
            }
            wl.screencopy_cursor(axial_wl::CaptureSource::Virtual(index))
                .is_some()
                || self.pending.iter().any(|(i, _)| *i == index)
        })
    }

    pub fn begin_capture(&mut self, viewport: usize) -> bool {
        self.submitted = if viewport != 0 {
            self.pending
                .iter()
                .position(|(i, _)| *i == viewport)
                .map(|at| self.pending.remove(at).unwrap().1)
        } else {
            self.primary.take()
        };
        self.submitted.is_some()
    }

    pub fn local_readback(&self, frame_id: u64, pixels: &[u8]) -> Option<FrameReadback> {
        self.submitted.as_ref().map(|_| FrameReadback {
            frame_id,
            pixels: pixels.to_vec(),
        })
    }

    pub fn complete(&mut self, result: Result<FrameReadback>) -> Result<()> {
        let reply = match result {
            Ok(frame) => Reply::Frame(frame),
            Err(e) if axial_renderer::is_device_lost(e.as_ref()) => return Err(e),
            Err(e) => Reply::Line(format!("ERR {e}")),
        };
        if let Some(sender) = self.submitted.take() {
            let _ = sender.send(reply);
        } else if let Reply::Line(error) = reply {
            eprintln!("axial: screencopy: {error}");
        }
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
            self.controls.seats.push(Agent {
                name: name.clone(),
                owner: None,
                camera: Camera::default(),
                pointer: self.desktop.pointer,
                cursor: CursorImageStatus::default_named(),
                focus: None,
                keys: HashSet::new(),
                buttons: HashSet::new(),
            });
            if index != 0 {
                self.control.add_seat(&name, keyboard, index < pool_start)?;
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
            let size = self.desktop.size;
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
                                if let Err(err) = serve(stream, index, size, readonly, &tx) {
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

    pub(super) fn refresh_agent_focus(&mut self) {
        let exclusive = self.desktop.exclusive_layer();
        for (index, agent) in self.controls.seats.iter_mut().enumerate().skip(1) {
            if self.controls.pool_start.is_some_and(|start| index >= start) && agent.owner.is_none()
            {
                continue;
            }
            self.control.select_seat(index);
            if !self.control.keyboard_is_grabbed() {
                agent.focus = agent.focus.take().filter(|root| {
                    self.desktop.surfaces.contains_key(root)
                        && (self.desktop.id(root).is_some() || self.desktop.focusable_layer(root))
                });
                self.control
                    .focus(exclusive.clone().or_else(|| agent.focus.clone()));
            }
        }
        self.control.select_seat(0);
    }

    fn layout_for(&self, index: usize, now: Instant) -> Layout {
        let mut desktop = self.desktop.view(&self.control);
        if index != 0 {
            let agent = &self.controls.seats[index];
            desktop.pointer_position = agent.pointer;
            desktop.viewport = Some(agent.camera);
        }
        self.wm.layout(&desktop, now)
    }

    pub(super) fn virtual_frame(
        &mut self,
        index: usize,
        cursor: bool,
        now: Instant,
    ) -> Result<(Layout, DrawList)> {
        self.control.select_seat(index);
        let layout = self.layout_for(index, now);
        self.control.select_seat(0);
        let list = if index == 0 {
            self.desktop.draw_at(
                &layout,
                self.desktop.pointer,
                &CursorImageStatus::Hidden,
                true,
                self.desktop.size,
            )?
        } else {
            let seat = &self.controls.seats[index];
            self.desktop.draw_at(
                &layout,
                seat.pointer,
                if cursor {
                    &seat.cursor
                } else {
                    &CursorImageStatus::Hidden
                },
                false,
                self.desktop.size,
            )?
        };
        Ok((layout, list))
    }

    fn request(&mut self, index: usize, line: &str, answer: Answer) -> Result<()> {
        let seat = &self.controls.seats[index];
        if self.controls.pool_start.is_some_and(|start| index >= start)
            && seat.owner.is_none()
            && !line.is_empty()
        {
            let name = line.strip_prefix("claim ").unwrap_or("");
            let reply = if name.is_empty()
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
                "ERR expected claim NAME with a unique name".into()
            } else {
                let seat = &mut self.controls.seats[index];
                seat.owner = Some(name.into());
                format!("OK {}", seat.name)
            };
            let _ = answer.send(Reply::Line(reply));
            return Ok(());
        }
        if line == "capture" {
            if index == 0 {
                self.controls.primary = Some(answer);
            } else {
                self.controls.pending.push_back((index, answer));
            }
            return Ok(());
        }
        self.control.select_seat(index);
        let result = self.command(index, line);
        self.control.select_seat(0);
        let reply = match result {
            Ok(response) => format!("OK {response}"),
            Err(e) => format!("ERR {e}"),
        };
        let _ = answer.send(Reply::Line(reply));
        self.drain_wayland()
    }

    fn command(&mut self, index: usize, line: &str) -> Result<String> {
        let time = Clock::<Monotonic>::new().now().as_millis();
        let mut args = line.split_ascii_whitespace();
        let op = args.next().unwrap_or("");
        let args: Vec<_> = args.collect();
        let [width, height] = self.desktop.size;
        let primary = index == 0;
        let seat = &mut self.controls.seats[index];
        match (op, args.as_slice()) {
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
                        seat.camera = Camera::default();
                        seat.pointer = self.desktop.pointer;
                        seat.cursor = CursorImageStatus::default_named();
                        self.control.pointer_motion(seat.pointer, None, time);
                    }
                }
            }
            ("info", []) => {
                let [x, y] = if primary {
                    self.desktop.pointer
                } else {
                    seat.pointer
                };
                let camera = self.layout_for(index, Instant::now()).camera;
                let [left, top] = camera.origin;
                let focus = self
                    .desktop
                    .view(&self.control)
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
                let scale = scale.parse()?;
                if !(0.05..=20.).contains(&scale) {
                    return Err("scale outside 0.05..20".into());
                }
                seat.camera = Camera {
                    origin: [x.parse()?, y.parse()?],
                    scale,
                    fractional_offset: [0.; 2],
                };
                self.repoint(index, time)?;
            }
            ("move", [x, y]) => {
                let pos = [x.parse::<f64>()?, y.parse::<f64>()?];
                if !(0. ..f64::from(width)).contains(&pos[0])
                    || !(0. ..f64::from(height)).contains(&pos[1])
                {
                    return Err("pointer outside viewport".into());
                }
                if primary {
                    let delta = [0, 1].map(|i| pos[i] - self.desktop.pointer[i]);
                    self.motion(pos, Some(delta), time)?;
                } else {
                    seat.pointer = pos;
                    self.repoint(index, time)?;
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
                    if pressed
                        && !self.control.pointer_is_grabbed()
                        && !self.control.keyboard_is_grabbed()
                        && self.desktop.exclusive_layer().is_none()
                    {
                        let focus = if let Some(layer) = hit.as_ref().and_then(|h| h.layer.as_ref())
                        {
                            if self.desktop.focusable_layer(layer) {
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

    fn repoint(&mut self, index: usize, time: u32) -> Result<Option<crate::draw::Hit>> {
        let layout = self.layout_for(index, Instant::now());
        let pointer = self.controls.seats[index].pointer;
        let grab = self.control.implicit_grab_surface();
        let hit = self.desktop.hit_at(&layout, grab.as_ref(), pointer)?;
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
    [width, height]: [u32; 2],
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
            Ok(Reply::Frame(frame)) => {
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
