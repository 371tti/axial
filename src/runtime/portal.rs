//! XDG GlobalShortcuts. Only the desktop portal can assert an application ID.
//! Session handles and key lifetimes stay here, user grants live in the keymap.
use super::{
    Clients, EventLoop, Generic, HashMap, Interest, Mode, PostAction, Result, Runtime, Wake,
    WindowManager,
};
use axial_config::bindings::{Chord, GlobalShortcut, ShortcutAction, ShortcutPrompt};
use dbus::{
    Message, MessageType, Path,
    arg::{PropMap, RefArg, Variant, prop_cast},
    blocking::{Connection, stdintf::org_freedesktop_dbus::RequestNameReply},
    channel::{BusType, Channel},
};
use std::{
    collections::{HashSet, VecDeque},
    os::fd::BorrowedFd,
    path::PathBuf,
    time::Duration,
};

const ROOT: &str = "/org/freedesktop/portal/desktop";
const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const BACKEND: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
const SESSION: &str = "org.freedesktop.impl.portal.Session";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const BUS: &str = "org.freedesktop.DBus";

type Handle = Path<'static>;
type Shortcuts = Vec<(String, PropMap)>;
type Target = (Handle, String);

#[derive(PartialEq)]
enum Phase {
    Queued,
    Showing(u32),
    Reloading,
}

struct Dialog {
    session: Handle,
    phase: Phase,
    request: Option<(Handle, Message)>, // ConfigureShortcuts returns immediately.
}

struct Session {
    app: String,
    actions: Option<Vec<ShortcutAction>>,
    bound: bool,
}

impl Session {
    fn grants<'a>(
        &'a self,
        grants: &'a [(Chord, GlobalShortcut)],
    ) -> impl Iterator<Item = &'a (Chord, GlobalShortcut)> {
        grants.iter().filter(|(_, grant)| {
            self.app == grant.app
                && self
                    .actions
                    .as_ref()
                    .is_none_or(|actions| actions.iter().any(|a| a.id == grant.id))
        })
    }

    fn shortcuts(&self, grants: &[(Chord, GlobalShortcut)]) -> Shortcuts {
        self.grants(grants)
            .map(|(_, g)| {
                (
                    g.id.clone(),
                    PropMap::from([
                        ("description".into(), value(g.description.clone())),
                        ("trigger_description".into(), value(g.trigger.clone())),
                    ]),
                )
            })
            .collect()
    }
}

fn value(v: impl RefArg + 'static) -> Variant<Box<dyn RefArg>> {
    Variant(Box::new(v))
}

pub(crate) struct Portal {
    bus: Connection,
    owner: String,
    path: PathBuf,
    sessions: HashMap<Handle, Session>,
    dialogs: VecDeque<Dialog>,
    grants: Vec<(Chord, GlobalShortcut)>,
    seats: Vec<(usize, String)>,
    active: HashMap<(usize, Chord), Vec<Target>>,
    held: HashMap<(usize, u32), Vec<Target>>,
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn start_portal(
        &mut self,
        events: &EventLoop<'_, Self>,
        path: &std::path::Path,
    ) -> Result<()> {
        let mut channel = Channel::get_private(BusType::Session)?;
        channel.set_watch_enabled(true);
        // SAFETY: the channel owns this watch for the duration of the dup.
        let fd = unsafe { BorrowedFd::borrow_raw(channel.watch().fd) }.try_clone_to_owned()?;
        let bus = Connection::from(channel);
        bus.add_match_no_cb("type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.portal.Desktop'")?;
        let proxy = bus.with_proxy(BUS, "/org/freedesktop/DBus", Duration::from_secs(2));
        let owner = match proxy.method_call(BUS, "GetNameOwner", (DESKTOP,)) {
            Ok((name,)) => name,
            Err(e) if e.name() == Some("org.freedesktop.DBus.Error.NameHasNoOwner") => {
                String::new()
            }
            Err(e) => return Err(e.into()),
        };
        if bus.request_name(
            "org.freedesktop.impl.portal.desktop.axial",
            false,
            false,
            true,
        )? != RequestNameReply::PrimaryOwner
        {
            return Err("portal backend already running".into());
        }
        let mut portal = Portal {
            bus,
            owner,
            path: std::path::absolute(path)?,
            sessions: HashMap::new(),
            dialogs: VecDeque::new(),
            seats: vec![],
            grants: self.wm.global_shortcuts().to_vec(),
            active: HashMap::new(),
            held: HashMap::new(),
        };
        portal.dispatch(&mut self.clients, self.control.locked())?;
        events.handle().insert_source(
            Generic::new(fd, Interest::READ, Mode::Level),
            |_, _, rt| {
                rt.wake |= Wake::CONTROL;
                let portal = rt
                    .portal
                    .as_mut()
                    .expect("Global shortcut dispatch requires the registered portal connection");
                if let Err(error) = portal.dispatch(&mut rt.clients, rt.control.locked()) {
                    crate::diagnostics::warn(format_args!("global shortcuts disabled: {error}"));
                    portal.cancel_dialogs(&mut rt.clients);
                    rt.portal = None;
                    return Ok(PostAction::Remove);
                }
                Ok(PostAction::Continue)
            },
        )?;
        self.portal = Some(portal);
        self.refresh_shortcut_seats();
        Ok(())
    }

    pub(super) fn refresh_shortcut_seats(&mut self) {
        let seats = self.shortcut_seats();
        if let Some(portal) = &mut self.portal {
            self.control.set_virtual_seats(
                seats
                    .iter()
                    .filter(|(_, name)| name.starts_with("virtual:"))
                    .map(|(_, name)| name.clone())
                    .collect(),
            );
            portal.seats = seats;
            portal.rebuild();
        }
    }

    pub(super) fn refresh_shortcuts(&mut self, success: bool) -> bool {
        let seats = self.shortcut_seats();
        self.portal.as_mut().is_some_and(|portal| {
            portal.seats = seats;
            portal.reloaded(self.wm.global_shortcuts(), success)
        })
    }
}

impl Portal {
    fn send(&self, msg: Message) {
        if self.bus.channel().send(msg).is_err() {
            eprintln!("axial: cannot send global shortcuts message");
        }
    }

    fn signal(&self, name: &str) -> Message {
        let mut signal = Message::new_signal(ROOT, BACKEND, name)
            .expect("Global shortcut signal requires a valid D-Bus path, interface and member");
        signal.set_destination(Some(self.owner.as_str().into()));
        signal
    }

    fn rebuild(&mut self) {
        self.active.clear();
        for (handle, session) in &self.sessions {
            if !session.bound {
                continue;
            }
            for (chord, grant) in session.grants(&self.grants) {
                for (index, name) in &self.seats {
                    if grant.seats.contains(name) {
                        self.active
                            .entry((*index, *chord))
                            .or_default()
                            .push((handle.clone(), grant.id.clone()));
                    }
                }
            }
        }
    }

    fn notify(&self, kind: &str, targets: &[Target], time: u32) {
        // The protocol has no seat field. A second seat holding the same
        // push-to-talk action must not cause an early release on the first.
        for target in targets {
            if !self.held.values().any(|held| held.contains(target)) {
                self.send(
                    self.signal(kind)
                        .append3(&target.0, &target.1, u64::from(time))
                        .append1(PropMap::new()),
                );
            }
        }
    }

    pub(crate) fn press(&mut self, seat: usize, modifiers: u8, key: u32, time: u32) -> bool {
        let chord = Chord {
            modifiers,
            key,
            prefix: None,
        };
        let Some(targets) = self.active.get(&(seat, chord)) else {
            return false;
        };
        self.notify("Activated", targets, time);
        self.held.insert((seat, key), targets.clone());
        true
    }

    pub(crate) fn release(&mut self, seat: usize, key: u32, time: u32) {
        if let Some(targets) = self.held.remove(&(seat, key)) {
            self.notify("Deactivated", &targets, time);
        }
    }

    fn respond(&self, reply: Message, code: u32, session: &Session) {
        let mut result = PropMap::new();
        if code == 0 {
            result.insert("shortcuts".into(), value(session.shortcuts(&self.grants)));
        }
        self.send(reply.append2(code, result));
    }

    fn finish(&mut self, index: usize, code: u32) {
        let dialog = self
            .dialogs
            .remove(index)
            .expect("Shortcut dialog completion must remove an outstanding request");
        if let Some((_, reply)) = dialog.request {
            let session = self
                .sessions
                .get_mut(&dialog.session)
                .expect("Shortcut dialog reply must still belong to a live portal session");
            session.bound = code == 0;
            self.respond(reply, code, &self.sessions[&dialog.session]);
        }
    }

    pub(super) fn exited(
        &mut self,
        pid: u32,
        status: std::process::ExitStatus,
        reload: &mut bool,
    ) -> bool {
        let Some(dialog) = self
            .dialogs
            .front_mut()
            .filter(|d| d.phase == Phase::Showing(pid))
        else {
            return false;
        };
        match status.code() {
            Some(0) => {
                // Reply only once the new keymap has actually taken effect.
                dialog.phase = Phase::Reloading;
                *reload = true;
            }
            Some(2) => self.finish(0, 1),
            _ => {
                eprintln!("axial: shortcut dialog exited with {status}");
                self.finish(0, 2);
            }
        }
        true
    }

    fn reloaded(&mut self, grants: &[(Chord, GlobalShortcut)], success: bool) -> bool {
        let old = std::mem::replace(&mut self.grants, grants.to_vec());
        for (handle, session) in &self.sessions {
            if session.bound && !session.grants(&old).eq(session.grants(grants)) {
                self.send(
                    self.signal("ShortcutsChanged")
                        .append2(handle, session.shortcuts(grants)),
                );
            }
        }
        let confirming = self
            .dialogs
            .front()
            .is_some_and(|d| d.phase == Phase::Reloading);
        if confirming {
            self.finish(0, if success { 0 } else { 2 });
        }
        self.rebuild();
        confirming
    }

    fn cancel(&mut self, index: usize, clients: &mut Clients) {
        if let Phase::Showing(pid) = self.dialogs[index].phase {
            clients.dismiss_dialog(pid);
        }
        self.finish(index, 1);
    }

    pub(super) fn lock(&mut self, clients: &mut Clients) {
        self.cancel_dialogs(clients);
        let time = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
            .now()
            .as_millis();
        while let Some(&(seat, code)) = self.held.keys().next() {
            self.release(seat, code, time);
        }
    }

    fn cancel_dialogs(&mut self, clients: &mut Clients) {
        while !self.dialogs.is_empty() {
            self.cancel(0, clients);
        }
    }

    fn prompt(
        &mut self,
        session: Handle,
        request: Option<(Handle, Message)>,
        locked: bool,
    ) -> Result<()> {
        if locked || self.dialogs.iter().any(|d| d.session == session) {
            return Err("shortcut configuration unavailable while locked or already open".into());
        }
        self.dialogs.push_back(Dialog {
            session,
            request,
            phase: Phase::Queued,
        });
        Ok(())
    }

    // Multiple apps can bind at login. Open each dialog on the latest config
    // so accepting one never invalidates an unrelated app's pending choices.
    pub(super) fn show_next(&mut self, clients: &mut Clients) {
        while let Some(dialog) = self
            .dialogs
            .front_mut()
            .filter(|d| d.phase == Phase::Queued)
        {
            let session = &self.sessions[&dialog.session];
            let prompt = ShortcutPrompt {
                app: session.app.clone(),
                seats: self.seats.iter().map(|(_, name)| name.clone()).collect(),
                actions: session.actions.clone().expect(
                    "Showing a queued shortcut dialog requires a previous BindShortcuts request",
                ),
            };
            match clients.shortcut_dialog(&self.path, &prompt) {
                Ok(pid) => dialog.phase = Phase::Showing(pid),
                Err(e) => {
                    eprintln!("axial: cannot show shortcut dialog: {e}");
                    self.finish(0, 2);
                }
            }
        }
    }

    fn dispatch(&mut self, clients: &mut Clients, locked: bool) -> Result<()> {
        let channel = self.bus.channel();
        channel
            .read_write(Some(Duration::ZERO))
            .map_err(|_| "session bus disconnected")?;
        while let Some(msg) = self.bus.channel().pop_message() {
            if msg.msg_type() == MessageType::Signal
                && msg.sender().as_deref() == Some(BUS)
                && msg.interface().as_deref() == Some(BUS)
                && msg.member().as_deref() == Some("NameOwnerChanged")
                && let Ok((DESKTOP, _, owner)) = msg.read3::<&str, &str, String>()
                && owner != self.owner
            {
                self.cancel_dialogs(clients);
                self.sessions.clear();
                self.active.clear();
                self.held.clear();
                self.owner = owner;
            }
            if msg.msg_type() != MessageType::MethodCall {
                continue;
            }
            let response = match self.call(&msg, clients, locked) {
                Ok(Some(reply)) => reply,
                Ok(None) => continue, // BindShortcuts awaits explicit user consent.
                Err(e) => {
                    eprintln!("axial: global shortcuts: {e}");
                    msg.error(
                        &"org.freedesktop.DBus.Error.Failed".into(),
                        c"Global shortcuts request failed",
                    )
                }
            };
            if !msg.get_no_reply() {
                self.send(response);
            }
        }
        Ok(())
    }

    fn call(
        &mut self,
        msg: &Message,
        clients: &mut Clients,
        locked: bool,
    ) -> Result<Option<Message>> {
        let path = msg.path().ok_or("missing path")?.into_static();
        let interface = msg.interface().ok_or("missing interface")?;
        let member = msg.member().ok_or("missing method")?;
        let reply = msg.method_return();
        if &*interface == "org.freedesktop.DBus.Properties" {
            let version = match msg.read1::<&str>()? {
                BACKEND => 2u32,
                SESSION => 1u32,
                _ => return Ok(Some(reply.append1(PropMap::new()))),
            };
            return Ok(Some(match &*member {
                "GetAll" => reply.append1(PropMap::from([("version".into(), value(version))])),
                "Get" if msg.read2::<&str, &str>()?.1 == "version" => {
                    reply.append1(Variant(version))
                }
                _ => return Err("unknown property".into()),
            }));
        }
        if self.owner.is_empty() || msg.sender().as_deref() != Some(&self.owner) {
            return Ok(Some(msg.error(
                &"org.freedesktop.DBus.Error.AccessDenied".into(),
                c"Only the desktop portal can bind shortcuts",
            )));
        }
        match (&*interface, &*member) {
            (SESSION, "Close") => {
                if let Some(index) = self.dialogs.iter().position(|d| d.session == path) {
                    self.cancel(index, clients);
                }
                self.sessions.remove(&path);
                self.held.retain(|_, targets| {
                    targets.retain(|(handle, _)| handle != &path);
                    !targets.is_empty()
                });
                self.rebuild();
            }
            (REQUEST, "Close") => {
                if let Some(index) = self
                    .dialogs
                    .iter()
                    .position(|d| d.request.as_ref().is_some_and(|(req, _)| req == &path))
                {
                    self.cancel(index, clients);
                }
            }
            (BACKEND, method) if &*path == ROOT => match method {
                "CreateSession" => {
                    let (_, handle, app, _) = msg.read4::<Handle, Handle, String, PropMap>()?;
                    if !valid_text(&app) || self.sessions.contains_key(&handle) {
                        return Err("invalid application or duplicate session".into());
                    }
                    self.sessions.insert(
                        handle,
                        Session {
                            app,
                            actions: None,
                            bound: false,
                        },
                    );
                    return Ok(Some(reply.append2(0u32, PropMap::new())));
                }
                "ListShortcuts" => {
                    let (_, handle) = msg.read2::<Handle, Handle>()?;
                    let session = self.sessions.get(&handle).ok_or("unknown session")?;
                    self.respond(reply, 0, session);
                    return Ok(None);
                }
                "BindShortcuts" => {
                    let (req, handle, list, _, _) =
                        msg.read5::<Handle, Handle, Shortcuts, &str, PropMap>()?;
                    let session = self.sessions.get_mut(&handle).ok_or("unknown session")?;
                    if session.actions.is_some() {
                        return Err("already attempted to bind".into());
                    }
                    let actions = actions(list)?;
                    let granted = actions.iter().all(|action| {
                        self.grants
                            .iter()
                            .any(|(_, g)| g.app == session.app && g.id == action.id)
                    });
                    session.actions = Some(actions);
                    if granted {
                        session.bound = true;
                        self.rebuild();
                        self.respond(reply, 0, &self.sessions[&handle]);
                    } else {
                        self.prompt(handle, Some((req, reply)), locked)?;
                    }
                    return Ok(None);
                }
                "ConfigureShortcuts" => {
                    let handle = msg.read1::<Handle>()?;
                    if !self
                        .sessions
                        .get(&handle)
                        .is_some_and(|session| session.bound)
                    {
                        return Err("bind shortcuts before configuring".into());
                    }
                    self.prompt(handle, None, locked)?;
                }
                _ => return Err("unknown shortcut method".into()),
            },
            _ => return Err("unknown interface".into()),
        }
        Ok(Some(reply))
    }
}

fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 512 && !s.contains(char::is_control)
}

fn actions(list: Shortcuts) -> Result<Vec<ShortcutAction>> {
    if list.len() > 256 {
        return Err("too many shortcuts".into());
    }
    let mut ids = HashSet::new();
    list.into_iter()
        .map(|(id, props)| {
            let description =
                prop_cast::<String>(&props, "description").ok_or("missing shortcut description")?;
            let preferred = prop_cast::<String>(&props, "preferred_trigger");
            if !valid_text(&id)
                || !ids.insert(id.clone())
                || !valid_text(description)
                || preferred.is_some_and(|s| !valid_text(s))
            {
                return Err("invalid shortcut or duplicate ID".into());
            }
            Ok(ShortcutAction {
                id,
                description: description.clone(),
                preferred: preferred.cloned(),
            })
        })
        .collect()
}
