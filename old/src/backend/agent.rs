//! Local, per-connection input seats for computer-use clients.

use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
};

use smithay::reexports::wayland_server::DisplayHandle;

use crate::state::App;

struct Client {
    id: u64,
    stream: UnixStream,
    pending: Vec<u8>,
}

pub struct AgentServer {
    listener: UnixListener,
    clients: Vec<Client>,
    next_id: u64,
    free_ids: Vec<u64>,
    path: PathBuf,
}

pub fn socket_path(vt: i32) -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("AXIAL_AGENT_SOCKET") {
        return Ok(path.into());
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "XDG_RUNTIME_DIR is not set"))?;
    Ok(PathBuf::from(runtime).join(format!("axial-agent-{vt}.sock")))
}

impl AgentServer {
    pub fn bind(path: &PathBuf) -> io::Result<Self> {
        if let Ok(metadata) = fs::symlink_metadata(path) {
            if !metadata.file_type().is_socket() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "agent socket path is not a socket",
                ));
            }
            fs::remove_file(path)?;
        }
        let listener = UnixListener::bind(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            clients: Vec::new(),
            next_id: 1,
            free_ids: Vec::new(),
            path: path.clone(),
        })
    }

    pub fn poll(&mut self, app: &mut App, display: &DisplayHandle, time: u32) -> io::Result<()> {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(true)?;
                    let id = self.free_ids.pop().unwrap_or_else(|| {
                        let id = self.next_id;
                        self.next_id += 1;
                        id
                    });
                    app.add_agent_input(display, id)?;
                    let mut client = Client {
                        id,
                        stream,
                        pending: Vec::new(),
                    };
                    writeln!(client.stream, "OK {id}")?;
                    self.clients.push(client);
                    log::info!("computer-use client {id} connected");
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error),
            }
        }

        let mut disconnected = Vec::new();
        for client in &mut self.clients {
            let mut closed = false;
            let mut bytes = [0u8; 4096];
            loop {
                match client.stream.read(&mut bytes) {
                    Ok(0) => {
                        closed = true;
                        break;
                    }
                    Ok(count) => client.pending.extend_from_slice(&bytes[..count]),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => {
                        disconnected.push(client.id);
                        break;
                    }
                }
                if client.pending.len() > 64 * 1024 {
                    disconnected.push(client.id);
                    break;
                }
            }
            if disconnected.contains(&client.id) {
                continue;
            }
            while let Some(newline) = client.pending.iter().position(|byte| *byte == b'\n') {
                let line = client.pending.drain(..=newline).collect::<Vec<_>>();
                let reply = execute(app, client.id, &String::from_utf8_lossy(&line), time);
                if writeln!(client.stream, "{reply}").is_err() {
                    disconnected.push(client.id);
                    break;
                }
            }
            if closed && !disconnected.contains(&client.id) {
                disconnected.push(client.id);
            }
        }
        self.clients
            .retain(|client| !disconnected.contains(&client.id));
        for id in disconnected {
            app.deactivate_agent_input(id, time);
            self.free_ids.push(id);
            log::info!("computer-use client {id} disconnected");
        }
        Ok(())
    }

    pub fn has_clients(&self) -> bool {
        !self.clients.is_empty()
    }
}

impl Drop for AgentServer {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn execute(app: &mut App, id: u64, line: &str, time: u32) -> String {
    let mut args = line.split_whitespace();
    match args.next() {
        Some("windows") => format!(
            "OK {}",
            app.wm
                .windows
                .iter()
                .map(|window| window.id.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        ),
        Some("focus") => match parse_one::<u64>(&mut args) {
            Some(window) if args.next().is_none() && app.agent_focus(id, window, time) => {
                "OK".into()
            }
            _ => "ERR unknown window or invalid request".into(),
        },
        Some("key") => {
            let key = parse_one::<u32>(&mut args);
            let state = parse_state(args.next());
            match (key, state, args.next()) {
                (Some(key), Some(state), None) if app.agent_key(id, key, state, time) => {
                    "OK".into()
                }
                _ => "ERR expected: key EVDEV_CODE down|up".into(),
            }
        }
        Some("motion") => {
            let dx = parse_one::<f64>(&mut args);
            let dy = parse_one::<f64>(&mut args);
            match (dx, dy, args.next()) {
                (Some(dx), Some(dy), None)
                    if dx.is_finite() && dy.is_finite() && app.agent_motion(id, dx, dy, time) =>
                {
                    "OK".into()
                }
                _ => "ERR expected: motion DX DY after selecting a window".into(),
            }
        }
        Some("button") => {
            let button = parse_one::<u16>(&mut args).map(u32::from);
            let state = parse_button_state(args.next());
            match (button, state, args.next()) {
                (Some(button), Some(state), None) if app.agent_button(id, button, state, time) => {
                    "OK".into()
                }
                _ => "ERR expected: button LINUX_CODE down|up after selecting a window".into(),
            }
        }
        Some("scroll") => {
            let steps = parse_one::<f64>(&mut args);
            match (steps, args.next()) {
                (Some(steps), None) if steps.is_finite() && app.agent_scroll(id, steps, time) => {
                    "OK".into()
                }
                _ => "ERR expected: scroll STEPS after selecting a window".into(),
            }
        }
        _ => "ERR commands: windows, focus, key, motion, button, scroll".into(),
    }
}

fn parse_one<T: std::str::FromStr>(args: &mut std::str::SplitWhitespace<'_>) -> Option<T> {
    args.next()?.parse().ok()
}

fn parse_state(value: Option<&str>) -> Option<smithay::backend::input::KeyState> {
    match value? {
        "down" => Some(smithay::backend::input::KeyState::Pressed),
        "up" => Some(smithay::backend::input::KeyState::Released),
        _ => None,
    }
}

fn parse_button_state(value: Option<&str>) -> Option<smithay::backend::input::ButtonState> {
    match value? {
        "down" => Some(smithay::backend::input::ButtonState::Pressed),
        "up" => Some(smithay::backend::input::ButtonState::Released),
        _ => None,
    }
}
