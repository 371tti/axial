//! Each UI inherits a private pair of pipes. No listening socket or global authority.
use super::*;
use axial_management::{Plan, Reply, State, decode_plan, send};
use calloop::channel;
use std::{
    io::{BufRead, BufReader, Read},
    sync::mpsc,
    thread,
};

type Request = (u32, Option<Plan>);

#[derive(Default)]
pub(crate) struct Management {
    requests: Option<channel::Sender<Request>>,
    session: Option<Session>,
    pub(super) changed: bool,
}

struct Session {
    pid: u32,
    replies: mpsc::SyncSender<Reply>,
    state: State,
}

impl Management {
    pub(crate) fn active(&self) -> bool {
        self.session.is_some()
    }
}

impl<W: WindowManager> Runtime<W> {
    pub(super) fn register_management(&mut self, events: &EventLoop<'_, Self>) -> Result<()> {
        let (tx, rx) = channel::channel();
        self.management.requests = Some(tx);
        events.handle().insert_source(rx, |event, _, rt| {
            if let channel::Event::Msg((pid, plan)) = event {
                rt.process(|rt| rt.management_request(pid, plan));
            }
        })?;
        Ok(())
    }

    pub(super) fn open_management(&mut self, mode: &str) -> Result<()> {
        if self.management.active() {
            return Ok(());
        }
        let (pid, input, output) = self
            .clients
            .management(mode, self.desktop.active_output())?;
        let tx = self.management.requests.as_ref().unwrap().clone();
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
                    let Ok(plan) = decode_plan(&line) else { break };
                    if tx.send((pid, Some(plan))).is_err() {
                        return;
                    }
                }
                let _ = tx.send((pid, None));
            })?;
        self.management.session = Some(Session {
            pid,
            replies,
            state: State {
                viewport: self.desktop.active,
                ..Default::default()
            },
        });
        self.management.changed = true;
        Ok(())
    }

    pub(super) fn publish_management(&mut self) {
        if !std::mem::take(&mut self.management.changed) {
            return;
        }
        let Some(session) = &mut self.management.session else {
            return;
        };
        if session.state.viewport != self.desktop.active
            || !self.desktop.outputs[self.desktop.active_output()].connected
        {
            self.management.session = None;
            return;
        }
        let mut state = self.wm.management_state(&self.desktop.view(&self.control));
        state.viewport = self.desktop.active;
        state.revision = session.state.revision;
        if session.state != state {
            state.revision += 1;
            if session
                .replies
                .try_send(Reply::State(state.clone()))
                .is_err()
            {
                eprintln!("axial: management client disconnected or stalled");
                self.management.session = None;
            } else {
                session.state = state;
            }
        }
    }

    fn management_request(&mut self, pid: u32, plan: Option<Plan>) -> Result<()> {
        if !self
            .management
            .session
            .as_ref()
            .is_some_and(|s| s.pid == pid)
        {
            return Ok(());
        }
        let Some(plan) = plan else {
            self.management.session = None;
            return Ok(());
        };
        self.management.changed = true;
        self.publish_management();
        let Some(session) = self.management.session.take() else {
            return Ok(());
        };
        if let Err(error) = session.state.validate(&plan) {
            if session
                .replies
                .try_send(Reply::Rejected(error.into()))
                .is_ok()
            {
                self.management.session = Some(session);
            }
            return Ok(());
        }
        let actions = self.wm.apply_plan(&self.desktop.view(&self.control), &plan);
        self.actions(actions)?;
        let _ = session.replies.try_send(Reply::Applied);
        Ok(())
    }
}
