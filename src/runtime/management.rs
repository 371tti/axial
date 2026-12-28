//! Each UI inherits a private pair of pipes. No listening socket or global authority.
use super::*;
use axial_management::{
    Execution, InputOwner, PanelRequest, Plan, PlanKind, Reply, SessionCommand, State, WindowInfo,
    send,
};
use calloop::channel;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read},
    sync::mpsc,
    thread,
};

type Request = (usize, u32, PanelRequest);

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

impl Session {
    fn refresh(
        &mut self,
        seat: usize,
        wm: &impl WindowManager<crate::Snapshot>,
        desktop: &Desktop,
        control: &WaylandControl,
    ) -> bool {
        let id = self.state.viewport;
        if (seat == 0 && id != desktop.active)
            || desktop
                .output_for(id)
                .is_some_and(|i| !desktop.outputs[i].connected)
        {
            return false;
        }
        let mut state = wm.management_state(&desktop.view_for(control, id));
        state.viewports = desktop
            .views
            .iter()
            .map(|(&id, view)| (id, view.name.clone()))
            .collect();
        self.publish(wm.palette(), state)
            .inspect_err(|e| eprintln!("axial: management client: {e}"))
            .is_ok()
    }

    fn publish(
        &mut self,
        palette: Option<axial_management::Palette>,
        mut state: State,
    ) -> Result<()> {
        if palette != self.palette {
            self.replies.try_send(Reply::Palette(palette))?;
            self.palette = palette;
        }
        state.revision = self.state.revision;
        if self.state != state {
            state.revision += 1;
            self.replies.try_send(Reply::State(state.clone()))?;
            self.state = state;
        }
        Ok(())
    }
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

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn register_management(&mut self, events: &EventLoop<'_, Self>) -> Result<()> {
        let (tx, rx) = channel::channel();
        self.management.requests = Some(tx);
        events.handle().insert_source(rx, |event, _, rt| {
            rt.wake |= super::Wake::CONTROL;
            if let channel::Event::Msg((seat, pid, request)) = event {
                rt.process(|rt| rt.management_request(seat, pid, request));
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
        let physical = self.desktop.output_for(viewport);
        let output = if physical.is_some() {
            name.clone()
        } else {
            format!("Axial-view-{name}")
        };
        let socket = self.control.layer_socket(viewport, physical)?;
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
                    let request = match serde_json::from_slice(&line) {
                        Ok(PanelRequest::Cancel) => break,
                        Ok(request) => request,
                        Err(error) => {
                            eprintln!("axial: invalid panel request: {error}");
                            break;
                        }
                    };
                    if tx.send((seat, pid, request)).is_err() {
                        return;
                    }
                }
                let _ = tx.send((seat, pid, PanelRequest::Cancel));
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
        let changed =
            std::mem::take(&mut self.management.changed) | self.control.take_metadata_change();
        if changed {
            self.management.sessions.retain(|&seat, session| {
                session.refresh(seat, &self.wm, &self.desktop, &self.control)
            });
        }
    }

    pub(super) fn execute_command(
        &mut self,
        state: &State,
        command: &str,
        preview: Option<u64>,
    ) -> Result<Plan> {
        let view = self.desktop.view_for(&self.control, state.viewport);
        let plan = axial_management::command::resolve_execution(command, state, preview)?;
        let response = self.wm.apply_plan(&view, &plan)?;
        self.apply_response(response)?;
        Ok(plan)
    }

    fn window_info(&self, window: &axial_management::Window) -> Result<WindowInfo> {
        let id = WindowId(window.id);
        let top = &self.desktop.windows()[&id];
        let root = top.wl_surface();
        let client = self
            .control
            .client_info(root)
            .ok_or("Window disconnected")?;
        let focused_by = self
            .inputs
            .iter()
            .enumerate()
            .filter(|(_, input)| input.window == Some(id))
            .map(|(i, _)| self.seat_label(i))
            .collect();
        // World bounds at the target zoom, independent of occlusion or capture activity.
        let viewports = self
            .viewports()
            .into_iter()
            .filter(|view| {
                let [lo, size] = view.visible;
                !window.minimized
                    && (0..2).all(|i| {
                        (window.rect.origin()[i] as f64) < lo[i] + size[i]
                            && lo[i] < window.rect.end()[i] as f64
                    })
            })
            .map(|view| view.name)
            .collect();
        Ok(WindowInfo {
            window: window.clone(),
            executable: crate::desktop::executable(root),
            viewports,
            focused_by,
            xwayland: matches!(top, axial_wl::Toplevel::X11(..)),
            single_seat: client.single_seat,
            input_owner: client.input_owner.map(|(i, devices)| {
                let seat = self.seat_label(i);
                match devices {
                    axial_wl::SharedDevices::Text => InputOwner::Text(seat),
                    axial_wl::SharedDevices::Both => InputOwner::Both(seat),
                    axial_wl::SharedDevices::Keyboard => InputOwner::Keyboard(seat),
                    axial_wl::SharedDevices::Pointer => InputOwner::Pointer(seat),
                }
            }),
            client_windows: self
                .desktop
                .windows()
                .values()
                .filter(|top| top.wl_surface().id().same_client_as(&root.id()))
                .count(),
            client_surfaces: client.surfaces,
            buffer_size: self.desktop.surfaces.get(root).map(|s| s.texture.size()),
        })
    }

    fn open_settings(&mut self, state: &State) -> Result<()> {
        let mut argv = vec![
            std::env::current_exe()?.with_file_name("axial-ui").into(),
            "settings".into(),
        ];
        if let Some(path) = &self.management.config_path {
            argv.extend(["--config".into(), path.into()]);
        }
        self.clients.launch_for(&argv, &mut self.control)?;
        // The UI handles page selection. Reveal its existing window on the
        // invoking Seat just as a taskbar activation would.
        if let Some(window) = state.windows.iter().find(|window| {
            window.process == "axial-ui"
                && matches!(window.app.as_str(), "axial" | "axial-settings")
        }) {
            self.update(Event::WindowActivateRequested(WindowId(window.id)))?;
        }
        Ok(())
    }

    fn panel_command(&mut self, seat: usize, state: &State, request: Execution) -> Result<Reply> {
        let plan = self.execute_command(state, &request.command, Some(request.revision))?;
        let mut ids = plan.tiles.iter().filter_map(|t| t.id).collect::<Vec<_>>();
        let mut reply = Reply::Applied;
        match plan.kind {
            PlanKind::Session(SessionCommand::Info(id)) => {
                let window = state.window(id).expect("resolved window");
                reply = Reply::Info(Box::new(self.window_info(window)?));
                ids.push(id);
            }
            PlanKind::Session(SessionCommand::Blur(target, mode)) => {
                if !self.renderer.supports_backdrop() {
                    return Err("Background blur is unavailable on this renderer".into());
                }
                self.desktop.blur.set(target.map(WindowId), mode);
                self.desktop.dirty |= Damage::WM;
                ids.extend(target);
            }
            PlanKind::Session(SessionCommand::WindowPriority(id, priority)) => {
                if let Some(priority) = priority {
                    self.desktop
                        .window_priorities
                        .insert(WindowId(id), priority);
                } else {
                    self.desktop.window_priorities.remove(&WindowId(id));
                }
                self.desktop.dirty |= Damage::WM;
                ids.push(id);
            }
            PlanKind::Session(SessionCommand::ViewportPriority(id, priority)) => {
                self.desktop.viewport_mut(id).priority = priority;
                self.desktop.dirty |= Damage::WM;
            }
            PlanKind::Session(SessionCommand::Settings) => self.open_settings(state)?,
            PlanKind::Session(SessionCommand::Reload) => self.reload = true,
            PlanKind::Session(SessionCommand::DebugDamage) => {
                if self.desktop.output_for(state.viewport).is_none() {
                    return Err("Damage display requires a physical output".into());
                }
                let scene = &mut self.desktop.viewport_mut(state.viewport).scene;
                scene.debug_damage = !scene.debug_damage;
                self.desktop.dirty |= Damage::OUTPUT;
            }
            _ => {}
        }
        self.management
            .memory
            .entry(seat)
            .or_default()
            .record(request, ids);
        Ok(reply)
    }

    fn management_request(&mut self, seat: usize, pid: u32, request: PanelRequest) -> Result<()> {
        let std::collections::hash_map::Entry::Occupied(entry) =
            self.management.sessions.entry(seat)
        else {
            return Ok(());
        };
        if entry.get().pid != pid {
            return Ok(());
        }
        let mut session = entry.remove();
        let PanelRequest::Execute(execution) = request else {
            return Ok(());
        };
        // Recheck only the invoking panel. Other sessions receive the batch's final state.
        if !session.refresh(seat, &self.wm, &self.desktop, &self.control) {
            return Ok(());
        }
        let previous = self.control.selected_seat();
        self.control.select_seat(seat);
        let result = self.panel_command(seat, &session.state, execution);
        self.control.select_seat(previous);
        let reply = result.unwrap_or_else(|error| Reply::Rejected(error.to_string()));
        let keep_open = !matches!(reply, Reply::Applied);
        if session.replies.try_send(reply).is_ok() && keep_open {
            self.management.sessions.insert(seat, session);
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
