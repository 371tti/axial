//! Xwayland owns X11 protocol state. Only associated surfaces enter the desktop.
mod selection;
use super::{
    ClientRole, ClientState, OutputMode, ProtocolState, Toplevel, ToplevelRequest, WaylandControl,
    WlEvent, layout, screencopy,
};
use smithay::{
    reexports::{
        calloop::{EventLoop, LoopHandle},
        wayland_server::{
            Client, Resource,
            backend::GlobalId,
            protocol::{wl_output::WlOutput, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Rectangle, Size},
    wayland::selection::SelectionTarget,
    wayland::xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    xwayland::{
        X11Surface, X11Wm, XWayland, XWaylandEvent, XwmHandler,
        xwm::{Reorder, ResizeEdge, WmWindowProperty, XwmId},
    },
};
use std::{
    collections::HashMap,
    error::Error,
    os::fd::{AsFd, OwnedFd},
    process::Stdio,
    rc::Rc,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(super) fn client_pid(x: &X11Surface) -> Option<u32> {
    *x.user_data()
        .get_or_insert(|| x.get_client_pid().ok().filter(|&pid| pid > 0))
}

pub(super) struct Server {
    pub(super) client: Client,
    selections: selection::Selections,
    shell: XWaylandShellState,
    handle: LoopHandle<'static, ProtocolState>,
    wm: Option<X11Wm>,
    theme: Option<String>,
    size: Size<i32, Logical>,
    global: GlobalId,
    pub(super) output: Option<WlOutput>,
    windows: HashMap<WlSurface, Rc<X11Surface>>,
    focused: Option<WlSurface>,
    stopped: bool,
}

impl Server {
    fn apply_theme(&mut self) {
        let Some(wm) = &mut self.wm else { return };
        let key = "Net/ThemeName".to_owned();
        if let Some(name) = &self.theme {
            report(wm.set_xsettings(std::iter::once((key, name.clone().into()))));
        } else {
            report(wm.remove_xsettings(std::iter::once(key)));
        }
    }

    pub(super) fn configure(
        &self,
        x: &X11Surface,
        size: Option<Size<i32, Logical>>,
        maximized: Option<bool>,
        fullscreen: Option<bool>,
    ) {
        if let Some(value) = maximized {
            report(x.set_maximized(value));
        }
        if let Some(value) = fullscreen {
            report(x.set_fullscreen(value));
        }
        if let Some(size) = size {
            report(x.configure(geometry(x, self.size, size)));
        }
    }

    pub(super) fn activate(&mut self, root: &WlSurface, x: &X11Surface, active: bool) {
        if active {
            self.focused = Some(root.clone());
            if let Some(wm) = &mut self.wm {
                report(wm.raise_window(x));
            }
        } else if self.focused.as_ref() == Some(root) {
            self.focused = None;
        }
        report(x.set_activated(active));
    }

    fn popup_parent(&self, popup: &X11Surface) -> Option<(&WlSurface, &Rc<X11Surface>)> {
        // A submenu may refer to another override-redirect window. The chain
        // is supplied by the client and need not be acyclic.
        let mut transient = popup.is_transient_for();
        for _ in 0..self.windows.len() {
            let Some(id) = transient else { break };
            let Some(parent) = self.windows.iter().find(|(_, x)| x.window_id() == id) else {
                // WM_TRANSIENT_FOR can refer to the root for group transients.
                transient = None;
                break;
            };
            if !parent.1.is_override_redirect() {
                return Some(parent);
            }
            transient = parent.1.is_transient_for();
        }
        if transient.is_some() {
            return None;
        }

        // Without WM_TRANSIENT_FOR prefer a unique owner. XIM candidates
        // belong to a separate process and follow the active X11 window.
        let focused = self
            .focused
            .as_ref()
            .and_then(|root| self.windows.get_key_value(root));
        if let Some(pid) = client_pid(popup) {
            let mut owners = self
                .windows
                .iter()
                .filter(|(_, x)| !x.is_override_redirect() && client_pid(x) == Some(pid));
            if let Some(owner) = owners.next() {
                return if owners.next().is_none() {
                    Some(owner)
                } else {
                    focused.filter(|(_, x)| client_pid(x) == Some(pid))
                };
            }
        }
        focused
    }
}

impl WaylandControl {
    pub fn set_x11_theme(&mut self, theme: Option<String>) {
        if let Some(server) = &mut self.state.x11
            && server.theme != theme
        {
            server.theme = theme;
            server.apply_theme();
        }
    }

    pub fn map_x11(&mut self, top: &Toplevel) {
        if let Toplevel::X11(root, x) = top {
            self.state
                .map_toplevel(top, [x.is_maximized(), x.is_hidden(), x.is_activated()]);
            // Xwayland can wait for its first callback before submitting the
            // configured size. Placement may move it offscreen before scanout.
            if self.grant_unshown(root) {
                self.finish_idle_callbacks(root);
            }
        }
    }

    pub fn start_xwayland(&mut self) -> Result<(String, OwnedFd)> {
        let primary = &self.state.outputs[0].monitor;
        let size = layout::logical_size(primary);
        let output = OutputMode::new(
            size.w as u32,
            size.h as u32,
            primary.current_mode().ok_or("no primary mode")?.refresh as u32,
        )
        .create("X11", "X11", (0, 0), Default::default())?;
        let events = EventLoop::<ProtocolState>::try_new()?;
        let fd = events.as_fd().try_clone_to_owned()?;
        let dh = &self.state.display;
        let (server, client) = XWayland::spawn(
            dh,
            None,
            std::iter::empty::<(&str, &str)>(),
            std::iter::empty::<&str>(),
            true,
            Stdio::null(),
            Stdio::inherit(),
            |data| {
                data.insert_if_missing_threadsafe(|| ClientState {
                    role: ClientRole::Xwayland.into(),
                    ..Default::default()
                });
            },
        )?;
        let name = format!(":{}", server.display_number());
        events.handle().insert_source(server, |event, _, state| {
            let server = state
                .x11
                .as_mut()
                .expect("Xwayland startup event arrived without server state");
            let result = match event {
                XWaylandEvent::Ready { x11_socket, .. } => X11Wm::start_wm(
                    server.handle.clone(),
                    &state.display,
                    x11_socket,
                    server.client.clone(),
                ),
                XWaylandEvent::Error => Err("Xwayland exited during startup".into()),
            };
            match result {
                Ok(wm) => {
                    server.wm = Some(wm);
                    server.apply_theme();
                    state.events.push_back(WlEvent::X11Ready);
                }
                Err(e) => {
                    eprintln!("axial: XWM startup failed: {e}");
                    server.stopped = true;
                }
            }
        })?;
        self.clients.push_back(client.id());
        self.state.x11 = Some(Server {
            client,
            selections: Default::default(),
            shell: XWaylandShellState::new::<ProtocolState>(dh),
            handle: events.handle(),
            wm: None,
            theme: None,
            size: (size.w, size.h).into(),
            global: screencopy::x11_output(dh, output),
            output: None,
            windows: HashMap::new(),
            focused: None,
            stopped: false,
        });
        self.x11_loop = Some(events);
        Ok((name, fd))
    }

    pub fn dispatch_x11(&mut self) -> bool {
        let Some(events) = &mut self.x11_loop else {
            return false;
        };
        if let Err(e) = events.dispatch(Duration::ZERO, &mut self.state) {
            eprintln!("axial: Xwayland dispatch: {e}");
            self.stop_x11();
        } else if self.state.x11.as_ref().is_some_and(|x| x.stopped) {
            self.stop_x11();
        }
        self.x11_loop.is_some()
    }

    fn stop_x11(&mut self) {
        // X11 can close before the Wayland socket. Smithay's surface
        // destruction hooks still need the shell's serial map.
        if let Some(x) = &self.state.x11 {
            self.disconnect(x.client.id(), super::DisconnectReason::ConnectionClosed);
        }
        if let Some(mut x) = self.state.x11.take() {
            x.withdraw(&self.state.display);
            self.x11_loop = None;
            self.state.retire_output(x.global);
            self.state.retire_output(x.shell.global());
            for (root, window) in x.windows {
                self.state.remove_x11(root, &window);
            }
            self.state.events.push_back(WlEvent::X11Stopped);
        }
    }
}

// The WM owns the grid cell. Fit the X11 content inside it without scaling
// text or changing the pointer transform. Xwayland's private output is 1:1.
fn fit_content(x: &X11Surface, size: Size<i32, Logical>) -> Size<i32, Logical> {
    let Some(hints) = x.size_hints() else {
        return size;
    };
    if x.is_fullscreen() || x.is_maximized() {
        return size;
    }
    let (min_w, min_h) = hints.min_size.or(hints.base_size).unwrap_or_default();
    let (bw, bh) = hints.base_size.unwrap_or((min_w, min_h));
    let (dw, dh) = hints.size_increment.unwrap_or((1, 1));
    let align = |value: i32, origin: i32, step: i32, min: i32| {
        if step > 1 && (0..=value).contains(&origin) {
            let snapped = value - (value - origin) % step;
            if snapped >= min.max(1) {
                return snapped;
            }
        }
        value
    };
    let mut w = align(size.w, bw, dw, min_w);
    let mut h = align(size.h, bh, dh, min_h);
    // ICCCM only subtracts an explicit base for aspect ratios.
    let (bx, by) = hints.base_size.unwrap_or_default();
    if let Some((lo, hi)) = hints.aspect
        && (0..w).contains(&bx)
        && (0..h).contains(&by)
    {
        let limit = |base: i32, other: i32, n: i32, d: i32| {
            (n > 0 && d > 0)
                .then(|| i64::from(base) + i64::from(other) * i64::from(n) / i64::from(d))
        };
        if let Some(width) = limit(bx, h - by, hi.numerator, hi.denominator)
            && (i64::from(min_w.max(1))..i64::from(w)).contains(&width)
        {
            w = align(width as i32, bw, dw, min_w);
        } else if let Some(height) = limit(by, w - bx, lo.denominator, lo.numerator)
            && (i64::from(min_h.max(1))..i64::from(h)).contains(&height)
        {
            h = align(height as i32, bh, dh, min_h);
        }
    }
    (w, h).into()
}

fn geometry(
    x: &X11Surface,
    screen: Size<i32, Logical>,
    allocation: Size<i32, Logical>,
) -> Rectangle<i32, Logical> {
    let size = fit_content(x, allocation);
    Rectangle::new(
        (
            ((screen.w - size.w) / 2).max(0),
            ((screen.h - size.h) / 2).max(0),
        )
            .into(),
        size,
    )
}

pub(super) fn report<T, E: std::fmt::Display>(r: std::result::Result<T, E>) {
    if let Err(e) = r {
        eprintln!("axial: X11: {e}");
    }
}

impl ProtocolState {
    pub(super) fn xwindow(&self, root: &WlSurface) -> Option<&Rc<X11Surface>> {
        self.x11.as_ref()?.windows.get(root)
    }

    fn remove_x11(&mut self, root: WlSurface, window: &X11Surface) {
        if window.is_override_redirect() {
            self.events.push_back(WlEvent::X11Popup(root, None));
        } else {
            self.unmap_toplevel(&root);
            self.events.push_back(WlEvent::ToplevelDestroyed(root));
        }
    }

    pub(super) fn forget_x11(&mut self, root: &WlSurface) {
        if let Some(server) = &mut self.x11
            && let Some(x) = server.windows.remove(root)
        {
            if server.focused.as_ref() == Some(root) {
                server.focused = None;
            }
            self.remove_x11(root.clone(), &x);
        }
    }

    fn x11_popup(&mut self, x: &X11Surface) {
        let Some(root) = x.wl_surface() else { return };
        let Some(server) = &self.x11 else { return };
        let placement = server.popup_parent(x).map(|(parent, w)| {
            let offset = x.last_configure().loc - w.last_configure().loc;
            (parent.clone(), [offset.x.into(), offset.y.into()])
        });
        self.events.push_back(WlEvent::X11Popup(root, placement));
    }

    fn x11_input(&self) -> smithay::input::Seat<Self> {
        let server = self
            .x11
            .as_ref()
            .expect("cannot resolve the X11 input seat without Xwayland");
        self.input_seat(self.primary_seat.clone(), &server.client.id())
    }

    fn drag_x11(&mut self, x: X11Surface, button: u32, edges: Option<[i8; 2]>) {
        let Some(root) = x.wl_surface() else { return };
        let seat = self.x11_input();
        let Some((name, pressed, point)) = self.click_grab(&root, seat, None) else {
            return;
        };
        // _NET_WM_MOVERESIZE carries an X button number, not a Wayland serial.
        let expected = match button {
            1 => 0x110,
            2 => 0x112,
            3 => 0x111,
            _ => return,
        };
        if pressed == expected {
            self.events
                .push_back(WlEvent::DragRequest(name, root, pressed, point, edges));
        }
    }

    fn request_x11(&mut self, x: &X11Surface, request: ToplevelRequest) {
        if let Some(root) = x.wl_surface() {
            self.events
                .push_back(WlEvent::ToplevelRequest(root, request));
        }
    }
}

impl XWaylandShellHandler for ProtocolState {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self
            .x11
            .as_mut()
            .expect("Xwayland shell callback arrived after server teardown")
            .shell
    }

    fn surface_associated(&mut self, _: XwmId, root: WlSurface, x: X11Surface) {
        if !root.is_alive() {
            return;
        }
        let server = self
            .x11
            .as_mut()
            .expect("cannot associate an X11 surface without Xwayland server state");
        let std::collections::hash_map::Entry::Vacant(slot) = server.windows.entry(root.clone())
        else {
            return;
        };
        let x = Rc::new(x);
        slot.insert(x.clone());
        if let Some(output) = &server.output {
            root.enter(output);
        }
        if x.is_override_redirect() {
            self.x11_popup(&x);
            return;
        }
        let top = Toplevel::X11(root, x.clone());
        self.events.push_back(WlEvent::ToplevelCreated(top));
        if x.is_fullscreen() {
            self.request_x11(&x, ToplevelRequest::Fullscreen(true));
        } else if x.is_maximized() {
            self.request_x11(&x, ToplevelRequest::Maximized(true));
        }
    }
}

impl XwmHandler for ProtocolState {
    fn xwm_state(&mut self, _: XwmId) -> &mut X11Wm {
        self.x11
            .as_mut()
            .and_then(|s| s.wm.as_mut())
            .expect("X11 event dispatch requires an initialized window manager")
    }
    fn new_window(&mut self, _: XwmId, _: X11Surface) {}
    fn new_override_redirect_window(&mut self, _: XwmId, _: X11Surface) {}
    fn map_window_request(&mut self, _: XwmId, x: X11Surface) {
        if let Some(server) = &self.x11 {
            report(x.configure(geometry(&x, server.size, x.last_configure().size)));
        }
        report(x.set_mapped(true));
    }
    fn mapped_override_redirect_window(&mut self, _: XwmId, x: X11Surface) {
        self.x11_popup(&x);
    }
    fn unmapped_window(&mut self, _: XwmId, x: X11Surface) {
        if let Some(root) = x.wl_surface() {
            self.forget_x11(&root);
        }
    }
    fn destroyed_window(&mut self, id: XwmId, x: X11Surface) {
        self.unmapped_window(id, x);
    }
    fn configure_request(
        &mut self,
        _: XwmId,
        x: X11Surface,
        _: Option<i32>,
        _: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _: Option<Reorder>,
    ) {
        let Some(server) = &self.x11 else { return };
        let size = x.last_configure().size;
        let requested = Size::from((
            w.map_or(size.w, |w| w as i32),
            h.map_or(size.h, |h| h as i32),
        ));
        if x.wl_surface().is_none() {
            report(x.configure(geometry(&x, server.size, requested)));
        } else if x.is_fullscreen() || x.is_maximized() || requested == size {
            report(x.configure(None));
        } else {
            self.request_x11(
                &x,
                ToplevelRequest::Resize([requested.w as u32, requested.h as u32]),
            );
        }
    }
    fn configure_notify(
        &mut self,
        _: XwmId,
        x: X11Surface,
        _: Rectangle<i32, Logical>,
        _: Option<u32>,
    ) {
        if x.is_override_redirect() {
            self.x11_popup(&x);
        }
    }
    fn property_notify(&mut self, _: XwmId, x: X11Surface, property: WmWindowProperty) {
        use WmWindowProperty::*;
        match property {
            TransientFor if x.is_override_redirect() => self.x11_popup(&x),
            Title | Class => {
                if let Some(root) = x.wl_surface()
                    && let Some(window) = self.xwindow(&root).cloned()
                {
                    self.update_toplevel(&Toplevel::X11(root, window));
                }
            }
            NormalHints | TransientFor | WindowType | Pid => self.metadata_changed = true,
            Protocols | Hints | MotifHints | StartupId | Opacity | FrameExtents => {}
        }
    }
    fn maximize_request(&mut self, _: XwmId, x: X11Surface) {
        self.request_x11(&x, ToplevelRequest::Maximized(true));
    }
    fn unmaximize_request(&mut self, _: XwmId, x: X11Surface) {
        self.request_x11(&x, ToplevelRequest::Maximized(false));
    }
    fn fullscreen_request(&mut self, _: XwmId, x: X11Surface) {
        self.request_x11(&x, ToplevelRequest::Fullscreen(true));
    }
    fn unfullscreen_request(&mut self, _: XwmId, x: X11Surface) {
        self.request_x11(&x, ToplevelRequest::Fullscreen(false));
    }
    fn minimize_request(&mut self, _: XwmId, x: X11Surface) {
        self.request_x11(&x, ToplevelRequest::Minimized(true));
    }
    fn unminimize_request(&mut self, _: XwmId, x: X11Surface) {
        self.request_x11(&x, ToplevelRequest::Minimized(false));
    }
    fn active_window_request(&mut self, _: XwmId, x: X11Surface, _: u32, _: Option<X11Surface>) {
        if !x.is_override_redirect()
            && !x.is_activated()
            && let Some(root) = x.wl_surface()
        {
            self.events.push_back(WlEvent::ActivationRequested(
                self.x11_input().name().into(),
                root,
            ));
        }
    }
    fn move_request(&mut self, _: XwmId, x: X11Surface, button: u32) {
        self.drag_x11(x, button, None);
    }
    fn resize_request(&mut self, _: XwmId, x: X11Surface, button: u32, edge: ResizeEdge) {
        use ResizeEdge::*;
        let edges = match edge {
            Left => [-1, 0],
            Right => [1, 0],
            Top => [0, 1],
            Bottom => [0, -1],
            TopLeft => [-1, 1],
            TopRight => [1, 1],
            BottomLeft => [-1, -1],
            BottomRight => [1, -1],
        };
        self.drag_x11(x, button, Some(edges));
    }
    fn allow_selection_access(&mut self, _: XwmId, _: SelectionTarget) -> bool {
        self.x11_seat().is_some()
    }
    fn send_selection(&mut self, _: XwmId, target: SelectionTarget, mime: String, fd: OwnedFd) {
        self.send_to_x11(target, mime, fd);
    }
    #[cfg(axial_smithay)]
    fn selection_pending(&mut self, _: XwmId, target: SelectionTarget, sequence: u64) {
        self.pending_x11_selection(target, sequence);
    }
    fn new_selection(&mut self, _: XwmId, target: SelectionTarget, types: Vec<String>) {
        self.receive_x11_selection(target, types);
    }
    fn cleared_selection(&mut self, _: XwmId, target: SelectionTarget) {
        if let Some(server) = &mut self.x11 {
            server.clear_offer(&self.display, target);
        }
    }
    fn disconnected(&mut self, _: XwmId) {
        if let Some(x) = &mut self.x11 {
            x.stopped = true;
        }
    }
}
