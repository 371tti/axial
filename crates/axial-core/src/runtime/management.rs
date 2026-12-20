//! Each UI inherits a private pair of pipes. No listening socket or global authority.
use super::*;
use axial_management::{Execution, Plan, PlanKind, Reply, SessionCommand, State, send};
use calloop::channel;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read},
    sync::mpsc,
    thread,
};

type Request = (usize, u32, Option<Execution>);

#[derive(Default)]
struct Memory {
    recent: Vec<u64>,
    history: Vec<(String, Vec<u64>)>,
}

impl Memory {
    fn record(&mut self, execution: Execution, ids: Vec<u64>) {
        self.history.retain(|(s, _)| *s != execution.command);
        self.history.insert(0, (execution.command, ids));
        self.history.truncate(execution.history_limit);
    }
}

#[derive(Default)]
pub(crate) struct Management {
    requests: Option<channel::Sender<Request>>,
    sessions: HashMap<usize, Session>,
    memory: HashMap<usize, Memory>,
    pub(super) changed: bool,
    pub(super) config_path: Option<std::path::PathBuf>,
}

struct Session {
    pid: u32,
    replies: mpsc::SyncSender<Reply>,
    state: State,
    palette: Option<axial_management::Palette>,
}

impl Management {
    pub(crate) fn active(&self, seat: usize) -> bool {
        self.sessions.contains_key(&seat)
    }

    pub(super) fn focused(&mut self, seat: usize, id: u64) {
        let recent = &mut self.memory.entry(seat).or_default().recent;
        recent.retain(|&old| old != id);
        recent.insert(0, id);
    }

    pub(super) fn forget(&mut self, id: u64) {
        for memory in self.memory.values_mut() {
            memory.recent.retain(|&old| old != id);
            memory.history.retain(|(_, ids)| !ids.contains(&id));
        }
    }

    pub(super) fn disconnect(&mut self, seat: usize, pooled: bool) {
        self.sessions.remove(&seat);
        if pooled {
            self.memory.remove(&seat);
        }
    }
}

impl<W: WindowManager> Runtime<W> {
    pub(super) fn register_management(&mut self, events: &EventLoop<'_, Self>) -> Result<()> {
        let (tx, rx) = channel::channel();
        self.management.requests = Some(tx);
        events.handle().insert_source(rx, |event, _, rt| {
            rt.wake |= super::Wake::CONTROL;
            if let channel::Event::Msg((seat, pid, plan)) = event {
                rt.process(|rt| rt.management_request(seat, pid, plan));
            }
        })?;
        Ok(())
    }

    pub(super) fn open_management(&mut self, initial: &str) -> Result<()> {
        let seat = self.control.selected_seat();
        if self.management.active(seat) {
            return Ok(());
        }
        let viewport = self.input_target().0;
        let name = &self.desktop.views[&viewport].name;
        let output = if self.desktop.output_for(viewport).is_some() {
            name.clone()
        } else {
            format!("Axial-view-{name}")
        };
        let socket = self
            .control
            .layer_socket(viewport, self.desktop.output_for(viewport))?;
        let (pid, input, output) = self.clients.management(initial, &output, socket)?;
        let tx = self
            .management
            .requests
            .as_ref()
            .expect("management requests are initialized before serving clients")
            .clone();
        let (replies, rx) = mpsc::sync_channel(8);
        thread::Builder::new()
            .name("management-replies".into())
            .spawn(move || {
                let mut input = std::io::BufWriter::new(input);
                for reply in rx {
                    if send(&mut input, &reply).is_err() {
                        break;
                    }
                }
            })?;
        thread::Builder::new()
            .name("management-requests".into())
            .spawn(move || {
                let mut reader = BufReader::new(output);
                loop {
                    let mut line = Vec::new();
                    if reader
                        .by_ref()
                        .take(1024 * 1024)
                        .read_until(b'\n', &mut line)
                        .is_err()
                        || !line.ends_with(b"\n")
                    {
                        break;
                    }
                    let Ok(request) = serde_json::from_slice(&line) else {
                        break;
                    };
                    if tx.send((seat, pid, Some(request))).is_err() {
                        return;
                    }
                }
                let _ = tx.send((seat, pid, None));
            })?;
        let memory = self.management.memory.entry(seat).or_default();
        replies.try_send(Reply::Context {
            history: memory.history.iter().map(|(s, _)| s.clone()).collect(),
            recent: memory.recent.clone(),
        })?;
        self.management.sessions.insert(
            seat,
            Session {
                pid,
                replies,
                palette: None,
                state: State {
                    viewport,
                    ..Default::default()
                },
            },
        );
        self.management.changed = true;
        Ok(())
    }

    pub(super) fn publish_management(&mut self) {
        if !std::mem::take(&mut self.management.changed) {
            return;
        }
        let selected = self.control.selected_seat();
        self.management.sessions.retain(|&seat, session| {
            let id = session.state.viewport;
            if (seat == 0 && id != self.desktop.active)
                || self
                    .desktop
                    .output_for(id)
                    .is_some_and(|i| !self.desktop.outputs[i].connected)
            {
                return false;
            }
            let palette = self.wm.palette();
            if palette != session.palette {
                if session.replies.try_send(Reply::Palette(palette)).is_err() {
                    eprintln!("axial: management client disconnected or stalled");
                    return false;
                }
                session.palette = palette;
            }
            self.control.select_seat(seat);
            let mut state = self
                .wm
                .management_state(&self.desktop.view_for(&self.control, id));
            state.viewport = id;
            state.revision = session.state.revision;
            if session.state != state {
                state.revision += 1;
                if session
                    .replies
                    .try_send(Reply::State(state.clone()))
                    .is_err()
                {
                    eprintln!("axial: management client disconnected or stalled");
                    return false;
                }
                session.state = state;
            }
            true
        });
        self.control.select_seat(selected);
    }

    pub(super) fn execute_command(&mut self, state: &State, command: &str) -> Result<Plan> {
        let view = self.desktop.view_for(&self.control, state.viewport);
        let (plan, actions) = self.wm.execute_command(&view, state, command)?;
        self.actions(actions)?;
        Ok(plan)
    }

    fn session_command(&mut self, action: SessionCommand, state: &State) -> Result<()> {
        let page = match action {
            SessionCommand::Info => "info",
            SessionCommand::Settings => "settings",
            SessionCommand::Reload => {
                self.reload = true;
                return Ok(());
            }
        };
        let mut argv = vec!["/proc/self/exe".into(), page.into()];
        if let Some(path) = &self.management.config_path {
            argv.extend(["--config".into(), path.into()]);
        }
        self.clients.launch_for(&argv, &mut self.control)?;
        // The UI handles page selection. Reveal its existing window on the
        // invoking Seat just as a taskbar activation would.
        if let Some(window) = state.windows.iter().find(|window| {
            window.process == "axial" && matches!(window.app.as_str(), "axial" | "axial-settings")
        }) {
            self.update(Event::WindowActivateRequested(WindowId(window.id)))?;
        }
        Ok(())
    }

    fn management_request(
        &mut self,
        seat: usize,
        pid: u32,
        request: Option<Execution>,
    ) -> Result<()> {
        if self
            .management
            .sessions
            .get(&seat)
            .is_none_or(|s| s.pid != pid)
        {
            return Ok(());
        }
        let Some(execution) = request else {
            self.management.sessions.remove(&seat);
            return Ok(());
        };
        self.management.changed = true;
        self.publish_management();
        let Some(session) = self.management.sessions.remove(&seat) else {
            return Ok(());
        };
        let applied = if execution.revision != session.state.revision {
            Err("Windows changed. Review the new preview and press Enter again.".into())
        } else {
            let previous = self.control.selected_seat();
            self.control.select_seat(seat);
            let result = self
                .execute_command(&session.state, &execution.command)
                .and_then(|plan| {
                    if let PlanKind::Session(action) = plan.kind {
                        self.session_command(action, &session.state)?;
                    }
                    Ok(plan)
                });
            self.control.select_seat(previous);
            result
        };
        match applied {
            Ok(plan) => {
                self.management
                    .memory
                    .entry(seat)
                    .or_default()
                    .record(execution, plan.tiles.iter().filter_map(|t| t.id).collect());
                let _ = session.replies.try_send(Reply::Applied);
            }
            Err(error) => {
                if session
                    .replies
                    .try_send(Reply::Rejected(error.to_string()))
                    .is_ok()
                {
                    self.management.sessions.insert(seat, session);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_seat_local_bounded_and_invalidated_on_destroy() {
        let mut wm = Management::default();

        for (seat, id) in [(0, 1), (0, 2), (0, 1), (0, 3), (1, 1)] {
            wm.memory.entry(seat).or_default().record(
                Execution {
                    revision: 1,
                    command: format!("call app#{id}"),
                    history_limit: 2,
                },
                vec![id],
            );
        }
        assert_eq!(wm.memory[&0].history[1].0, "call app#1");
        wm.forget(1);
        assert_eq!(wm.memory[&0].history.len(), 1);
        assert_eq!(wm.memory[&0].history[0].0, "call app#3");
        assert!(wm.memory[&1].history.is_empty());
    }
}
