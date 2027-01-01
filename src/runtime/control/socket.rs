//! Control v1 sockets, framing and grammar. Only typed operations cross into the event loop.
use super::{
    Access, Action, Answer, Command, KeyboardConfig, Reply, Runtime, SeatInput, ViewRequest,
    ViewportIcon, WindowManager, respond,
};
use crate::{Result, stats::Wake};
use axial_management::control::{self, CameraCommand, valid_name};
use calloop::{EventLoop, Interest, Mode, PostAction, channel, generic::Generic};
use nix::sys::socket::{ControlMessage, MsgFlags, getsockopt, sendmsg, sockopt::PeerCredentials};
use smallvec::SmallVec;
use smithay::reexports::wayland_server::ListeningSocket;
use std::{
    collections::HashSet,
    io::{self, BufRead, BufReader, Read, Write},
    ops::Range,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
    sync::mpsc,
    time::Duration,
};

// A listener offers a range of seats. A connection owns one of them.
#[derive(Clone, Copy)]
enum Endpoint<T> {
    Views,
    Seat(T, Access),
}

enum Request {
    Views(ViewRequest, Answer),
    Seat(usize, Command, Answer),
    Disconnect(usize, Access),
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(in crate::runtime) fn register_controls(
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
        let tx = Self::control_channel(event_loop)?;
        let listen = |name: &str, endpoint| Self::listen(event_loop, &tx, name, endpoint);
        if capture || primary_input {
            let access = if primary_input {
                Access::Control
            } else {
                Access::Observe
            };
            listen("seat0", Endpoint::Seat(0..1, access))?;
        }
        for name in names.iter().filter(|s| *s != "seat0") {
            let id = self.create_viewport(name, self.desktop.size, ViewportIcon::Virtual)?;
            let index = self.register_seat(name.clone(), Some(id), keyboard)?;
            listen(name, Endpoint::Seat(index..index + 1, Access::Control))?;
        }
        if reserved > 0 {
            let start = self.controls.seats.len();
            self.controls.pool_start = Some(start);
            for n in 1..=reserved {
                self.register_seat(format!("reserved-{n}"), None, keyboard)?;
            }
            listen(
                "pool",
                Endpoint::Seat(start..start + reserved, Access::Control),
            )?;
        }
        if capture {
            listen("views", Endpoint::Views)?;
        }
        Ok(())
    }

    pub(in crate::runtime) fn register_greeter_controls(
        &self,
        event_loop: &EventLoop<'_, Self>,
    ) -> Result<()> {
        let tx = Self::control_channel(event_loop)?;
        Self::listen(event_loop, &tx, "views", Endpoint::Views)?;
        Self::listen(
            event_loop,
            &tx,
            "pool",
            Endpoint::Seat(0..1, Access::Control),
        )
    }

    fn control_channel(event_loop: &EventLoop<'_, Self>) -> Result<channel::Sender<Request>> {
        let handle = event_loop.handle();
        let (tx, rx) = channel::channel::<Request>();
        handle.insert_source(rx, |msg, _, rt| {
            rt.wake |= Wake::CONTROL;
            if let channel::Event::Msg(request) = msg {
                rt.process(|rt| match request {
                    Request::Views(view, answer) => respond(answer, rt.view_request(view)),
                    Request::Seat(index, command, answer) => {
                        rt.seat_request(index, command, answer)
                    }
                    Request::Disconnect(index, access) => rt.disconnect(index, access),
                });
            }
        })?;
        Ok(tx)
    }

    fn listen(
        event_loop: &EventLoop<'_, Self>,
        tx: &channel::Sender<Request>,
        name: &str,
        endpoint: Endpoint<Range<usize>>,
    ) -> Result<()> {
        let socket = format!("axial-{name}.sock");
        let listener = ListeningSocket::bind(&socket)?;
        eprintln!("Axial {name} socket {socket}");
        let tx = tx.clone();
        event_loop.handle().insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            move |_, listener, rt| {
                rt.wake |= Wake::CONTROL;
                let Some(stream) = listener.accept()? else {
                    return Ok(PostAction::Continue);
                };
                if let Some(login) = &rt.greeter {
                    let peer = getsockopt(&stream, PeerCredentials)?;
                    if !login.owns_rd(peer.pid() as u32) {
                        return Ok(PostAction::Continue);
                    }
                }
                let connection = match &endpoint {
                    Endpoint::Views => Endpoint::Views,
                    Endpoint::Seat(indices, access) => {
                        let Some(index) = indices.clone().find(|&i| {
                            !rt.controls.seats[i].connected
                                && (i == 0 || !rt.physical_seats.contains(&i))
                        }) else {
                            return Ok(PostAction::Continue);
                        };
                        // Reserve before the first claim, until Disconnect is processed.
                        rt.controls.seats[index].connected = true;
                        Endpoint::Seat(index, *access)
                    }
                };
                let tx = tx.clone();
                std::thread::Builder::new()
                    .name(socket.clone())
                    .spawn(move || {
                        if let Err(err) = serve(stream, connection, &tx) {
                            eprintln!("axial: control connection: {err}");
                        }
                        if let Endpoint::Seat(index, access) = connection {
                            let _ = tx.send(Request::Disconnect(index, access));
                        }
                    })?;
                Ok(PostAction::Continue)
            },
        )?;
        Ok(())
    }
}

fn name(value: &str) -> Result<String> {
    if !valid_name(value) {
        return Err("invalid name".into());
    }
    Ok(value.into())
}

// The longest fixed-arity request has four fields. Keep a fifth to reject
// trailing arguments. Text and WMC consume the original payload instead.
fn words(fields: std::str::SplitAsciiWhitespace<'_>) -> SmallVec<[&str; 5]> {
    fields.take(5).collect()
}

fn view(line: &str) -> Result<ViewRequest> {
    Ok(match words(line.split_ascii_whitespace()).as_slice() {
        ["list"] => ViewRequest::List,
        ["mcp"] => ViewRequest::Mcp,
        ["current"] => ViewRequest::Current,
        ["open", value] => ViewRequest::Open((*value).into()),
        ["create", value, extent, tag @ ..] => {
            let icon = match tag {
                [] => ViewportIcon::Virtual,
                ["mcp"] => ViewportIcon::Mcp,
                ["rd"] => ViewportIcon::Remote,
                _ => return Err("expected a viewport icon of mcp or rd".into()),
            };
            let (w, h) = extent.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
            ViewRequest::Create(name(value)?, [w.parse()?, h.parse()?], icon)
        }
        _ => {
            return Err(
                "expected list, current, open NAME or create NAME WIDTHxHEIGHT [mcp|rd]".into(),
            );
        }
    })
}

fn pressed(state: &str) -> Result<bool> {
    match state {
        "down" => Ok(true),
        "up" => Ok(false),
        _ => Err("expected down or up".into()),
    }
}

fn seat(line: &str) -> Result<Command> {
    let (target, body) = if let Some(header) = line.strip_prefix("target ") {
        let mut fields = header.splitn(3, ' ');
        let id = fields.next().ok_or("missing viewport ID")?.parse()?;
        let generation = fields.next().ok_or("missing capture generation")?.parse()?;
        (
            Some((id, generation)),
            fields.next().ok_or("missing input command")?.trim_start(),
        )
    } else {
        (None, line)
    };
    let mut fields = body.split_ascii_whitespace();
    let op = fields.next().ok_or("missing command")?;
    let payload = body[op.len()..].trim_start();
    let action = match op {
        "wmc" => Action::Wmc(payload.into()),
        "text" if target.is_some() => {
            let text: String = serde_json::from_str(payload).map_err(|_| "invalid text payload")?;
            if !control::valid_text(&text) {
                return Err("expected 1–4000 UTF-8 bytes without NUL".into());
            }
            Action::Input(SeatInput::Text(text))
        }
        _ => match (op, words(fields).as_slice()) {
            ("attach", [value]) => Action::Attach((*value).into()),
            ("info", []) => Action::Info,
            ("viewports", []) => Action::Viewports,
            ("windows", []) => Action::Windows,
            ("view", [x, y]) => Action::Camera(CameraCommand::View([x.parse()?, y.parse()?])),
            ("pan", [x, y]) => Action::Camera(CameraCommand::Pan([x.parse()?, y.parse()?])),
            ("zoom", [scale]) => {
                let scale = scale.parse()?;
                if !(0.05..=20.).contains(&scale) {
                    return Err("zoom must be between 0.05 and 20".into());
                }
                Action::Camera(CameraCommand::Zoom(scale))
            }
            ("move" | "motion", [x, y]) => {
                let xy = [x.parse::<f64>()?, y.parse::<f64>()?];
                if op == "motion" {
                    if !xy.iter().all(|n| n.abs() <= i32::MAX as f64) {
                        return Err("invalid pointer delta".into());
                    }
                    Action::Input(SeatInput::Motion(xy))
                } else {
                    if !xy.iter().all(|n| n.is_finite()) {
                        return Err("invalid pointer position".into());
                    }
                    Action::Input(SeatInput::Move(xy))
                }
            }
            ("key", [code, state]) => {
                let code: u32 = code.parse()?;
                if !(1..=767).contains(&code) {
                    return Err("expected an evdev key".into());
                }
                Action::Input(SeatInput::Key(code + 8, pressed(state)?))
            }
            ("button", [code, state]) => {
                let code: u32 = code.parse()?;
                if !(0x110..=0x11f).contains(&code) {
                    return Err("expected an evdev mouse button".into());
                }
                Action::Input(SeatInput::Button(code, pressed(state)?))
            }
            ("scroll", [x, y]) => {
                let delta = [x.parse()?, y.parse()?];
                if !delta.iter().all(|d| (-1000..=1000).contains(d)) {
                    return Err("scroll exceeds 1000 steps".into());
                }
                Action::Input(SeatInput::Scroll(delta))
            }
            _ if target.is_some() => return Err("expected attach or input".into()),
            ("claim", [value]) => return Ok(Command::Claim(name(value)?)),
            ("create", [value]) => return Ok(Command::Create(name(value)?)),
            ("destroy", [value]) => return Ok(Command::Destroy((*value).into())),
            ("detach", []) => return Ok(Command::Detach),
            ("list", []) => return Ok(Command::List),
            ("capture", []) => return Ok(Command::Capture(None)),
            ("capture", [value]) => return Ok(Command::Capture(Some((*value).into()))),
            _ => return Err("invalid command or arguments".into()),
        },
    };
    Ok(Command::Viewport(target, action))
}

fn parse(connection: Endpoint<usize>, line: &str, answer: Answer) -> Result<Request> {
    Ok(match connection {
        Endpoint::Seat(index, _) => Request::Seat(index, seat(line)?, answer),
        Endpoint::Views => Request::Views(view(line)?, answer),
    })
}

fn descriptor(stream: &mut UnixStream, fd: OwnedFd, metadata: &str) -> io::Result<()> {
    sendmsg::<()>(
        stream.as_raw_fd(),
        &[io::IoSlice::new(b"F")],
        &[ControlMessage::ScmRights(&[fd.as_raw_fd()])],
        MsgFlags::MSG_NOSIGNAL,
        None,
    )?;
    writeln!(stream, "{metadata}")
}

fn write_reply(stream: &mut UnixStream, reply: Reply) -> io::Result<()> {
    match reply {
        Reply::Error(e) => writeln!(stream, "ERR {}", e.replace(['\r', '\n'], " ")),
        Reply::Done => writeln!(stream, "OK "),
        Reply::Claimed(name) => writeln!(stream, "OK {name}"),
        Reply::Created(id) => writeln!(stream, "OK {id}"),
        Reply::List(names) => writeln!(stream, "OK {}", names.join(" ")),
        Reply::Info {
            size: [w, h],
            pointer: [x, y],
            origin: [left, bottom],
            scale,
            focus,
        } => writeln!(stream, "OK {w} {h} {x} {y} {left} {bottom} {scale} {focus}"),
        Reply::Viewports(views) => writeln!(stream, "OK {}", serde_json::to_string(&views)?),
        Reply::Windows(windows) => writeln!(stream, "OK {}", serde_json::to_string(&windows)?),
        Reply::Wmc(plan) => writeln!(
            stream,
            "OK {}",
            serde_json::to_string(&control::WmcResult::from(plan))?
        ),
        Reply::Mcp(fd) => descriptor(stream, fd, "mcp"),
        Reply::View {
            fd,
            id,
            output,
            size: [w, h],
            generation,
            name,
        } => descriptor(
            stream,
            fd,
            &format!("{id} {output} {w}x{h} {generation} {name}"),
        ),
        Reply::Frame {
            size: [width, height],
            frame_id,
            pixels,
        } => {
            writeln!(stream, "BGRA8 {width} {height} {frame_id}")?;
            stream.write_all(&pixels)
        }
    }
}

fn serve(
    stream: UnixStream,
    connection: Endpoint<usize>,
    tx: &channel::Sender<Request>,
) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut stream = BufReader::new(stream);
    let observe = matches!(connection, Endpoint::Seat(_, Access::Observe));
    let mut line = String::new();
    loop {
        line.clear();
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
        if line.is_empty() || (observe && !matches!(line, "capture" | "info")) {
            writeln!(stream.get_mut(), "ERR command unavailable")?;
            continue;
        }
        let (answer, rx) = mpsc::channel();
        let request = match parse(connection, line, answer) {
            Ok(request) => request,
            Err(e) => {
                write_reply(stream.get_mut(), Reply::Error(e.to_string()))?;
                continue;
            }
        };
        if tx.send(request).is_err() {
            return Ok(());
        }
        let Ok(reply) = rx.recv() else { return Ok(()) };
        write_reply(stream.get_mut(), reply)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_fields_never_turn_into_a_valid_request() {
        assert!(view("create test 800x600 rd extra").is_err());
        assert!(seat("target 1 4 key 38 down extra").is_err());
    }

    #[test]
    fn target_cannot_be_ignored_or_omitted_for_text() -> Result<()> {
        for line in [
            "target 1 4 capture",
            "target 1 4 claim guest",
            "target 1 4 detach",
            r#"text "hello""#,
            r#"target 1 4 text "bad\u0000text""#,
        ] {
            assert!(seat(line).is_err(), "{line}");
        }
        let message = " \n日本語  ";
        let json = serde_json::to_string(message)?;
        let command = seat(&format!("target 1 4 text {json}"))?;
        assert!(
            matches!(command, Command::Viewport(Some((1, 4)), Action::Input(SeatInput::Text(value))) if value == message)
        );
        Ok(())
    }
}
