//! Control v1 framing and grammar. Only typed operations cross into the event loop.
use super::{
    Access, Action, Answer, Command, Reply, Request, SeatInput, ViewRequest, ViewportIcon,
};
use crate::Result;
use axial_management::control::{self, CameraCommand, valid_name};
use calloop::channel;
use nix::sys::socket::{ControlMessage, MsgFlags, sendmsg};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::mpsc,
    time::Duration,
};

fn name(value: &str) -> Result<String> {
    if !valid_name(value) {
        return Err("invalid name".into());
    }
    Ok(value.into())
}

fn view(line: &str) -> Result<ViewRequest> {
    Ok(
        match line.split_ascii_whitespace().collect::<Vec<_>>().as_slice() {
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
        },
    )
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
        _ => match (op, fields.collect::<Vec<_>>().as_slice()) {
            ("attach", [value]) => Action::Assign(Some((*value).into())),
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
            ("claim", [value]) => Action::Claim(name(value)?),
            ("create", [value]) => Action::Create(name(value)?),
            ("destroy", [value]) => Action::Destroy((*value).into()),
            ("detach", []) => Action::Assign(None),
            ("list", []) => Action::List,
            ("capture", []) => Action::Capture(None),
            ("capture", [value]) => Action::Capture(Some((*value).into())),
            _ => return Err("invalid command or arguments".into()),
        },
    };
    Ok(Command { target, action })
}

fn parse(index: Option<usize>, line: &str, answer: Answer) -> Result<Request> {
    Ok(match index {
        Some(index) => Request::Seat(index, seat(line)?, answer),
        None => Request::Views(view(line)?, answer),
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

pub(super) fn serve(
    stream: UnixStream,
    index: Option<usize>,
    access: Access,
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
        if line.is_empty() || (access == Access::Observe && !matches!(line, "capture" | "info")) {
            writeln!(stream.get_mut(), "ERR command unavailable")?;
            continue;
        }
        let (answer, rx) = mpsc::channel();
        let request = match parse(index, line, answer) {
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
        assert_eq!(command.target, Some((1, 4)));
        assert!(
            matches!(command.action, Action::Input(SeatInput::Text(value)) if value == message)
        );
        Ok(())
    }
}
