use super::{ProtocolState, WaylandControl, screencopy::access};
use smithay::{
    output::Output,
    reexports::{
        wayland_protocols_wlr::output_management::v1::server::{
            zwlr_output_configuration_head_v1::{
                self as prop, ZwlrOutputConfigurationHeadV1 as Settings,
            },
            zwlr_output_configuration_v1::{self as config, ZwlrOutputConfigurationV1 as Config},
            zwlr_output_head_v1::ZwlrOutputHeadV1 as Head,
            zwlr_output_manager_v1::{self as manager, ZwlrOutputManagerV1 as Manager},
            zwlr_output_mode_v1::ZwlrOutputModeV1 as Mode,
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
            backend::{ClientId, ObjectId},
            protocol::wl_output::Transform,
        },
    },
};
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::PathBuf,
    sync::Mutex,
};

#[derive(Default)]
pub(super) struct Layout {
    serial: u32,
    clients: Vec<Binding>,
    path: Option<PathBuf>,
    positions: BTreeMap<String, (i32, i32)>,
}

impl Layout {
    pub(super) fn position(&self, name: &str) -> Option<(i32, i32)> {
        self.positions.get(name).copied()
    }

    fn save(&mut self, heads: &HashMap<usize, Change>) -> io::Result<()> {
        // Preserve disconnected connectors. Commit the whole proposal before
        // announcing success or changing any live wl_output.
        let mut next = self.positions.clone();
        for h in heads.values() {
            let position = h
                .position
                .unwrap_or_else(|| h.output.current_location().into());
            next.insert(h.output.name(), position);
        }
        if next == self.positions {
            return Ok(());
        }
        let path = self
            .path
            .as_ref()
            .expect("only enabled output management receives Apply");
        let dir = path.parent().expect("output state has a parent directory");
        fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file(), &next)?;
        file.persist(path)?;
        self.positions = next;
        Ok(())
    }
}

struct Binding {
    manager: Manager,
    heads: HashMap<usize, (Head, Mode)>,
}

impl Binding {
    fn add(&mut self, display: &DisplayHandle, i: usize, output: &Output) {
        let Some(client) = self.manager.client() else {
            return;
        };
        let version = self.manager.version();
        let Ok(head) =
            client.create_resource::<Head, _, ProtocolState>(display, version, (i, output.clone()))
        else {
            return;
        };
        let Ok(mode) =
            client.create_resource::<Mode, _, ProtocolState>(display, version, output.clone())
        else {
            return;
        };
        let current = output.current_mode().expect("output has a current mode");
        self.manager.head(&head);
        head.name(output.name());
        head.description(output.description());
        head.mode(&mode);
        mode.size(current.size.w, current.size.h);
        mode.refresh(current.refresh);
        mode.preferred();
        head.enabled(1);
        head.current_mode(&mode);
        let p = output.current_location();
        head.position(p.x, p.y);
        head.transform(Transform::Normal);
        head.scale(1.);
        self.heads.insert(i, (head, mode));
    }
}

impl ProtocolState {
    fn apply_positions(&mut self, heads: &HashMap<usize, Change>) {
        let mut changed = false;
        for (&i, h) in heads {
            if let Some((x, y)) = h.position
                && h.output.current_location() != (x, y).into()
            {
                h.output
                    .change_current_state(None, None, None, Some((x, y).into()));
                for b in &self.layout.clients {
                    let head = &b.heads[&i].0;
                    if head.is_alive() {
                        head.position(x, y);
                    }
                }
                changed = true;
            }
        }
        if changed {
            self.layout.serial = self.layout.serial.wrapping_add(1);
            for b in &self.layout.clients {
                b.manager.done(self.layout.serial);
            }
        }
    }
    pub(super) fn layout_changed(&mut self, i: usize) {
        self.desktop_changed();
        self.layout.serial = self.layout.serial.wrapping_add(1);
        for binding in &mut self.layout.clients {
            if self.output_globals[i].is_some() {
                binding.add(&self.display, i, &self.outputs[i]);
            } else if let Some((head, mode)) = binding.heads.remove(&i) {
                // v3 clients may release either resource before removal.
                if mode.is_alive() {
                    mode.finished();
                }
                if head.is_alive() {
                    head.finished();
                }
                if binding.manager.version() < 3 {
                    // Legacy clients have no release request.
                    let backend = self.display.backend_handle();
                    for id in [mode.id(), head.id()] {
                        let _ = backend.destroy_object::<Self>(&id);
                    }
                }
            }
            binding.manager.done(self.layout.serial);
        }
    }
}

impl WaylandControl {
    pub fn enable_output_management(&mut self, path: PathBuf) {
        let layout = &mut self.state.layout;
        match fs::read(&path).and_then(|data| Ok(serde_json::from_slice(&data)?)) {
            Ok(positions) => layout.positions = positions,
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(err) => eprintln!("Axial: cannot load {}: {err}", path.display()),
        }
        layout.path = Some(path);
        for output in &self.state.outputs {
            if let Some(position) = layout.position(&output.name()) {
                output.change_current_state(None, None, None, Some(position.into()));
            }
        }
        self.state
            .display
            .create_global::<ProtocolState, Manager, _>(3, ());
    }

    // Trace the motion across touching edges only. A large delta cannot jump a gap.
    pub fn pointer_output(
        &self,
        mut index: usize,
        mut start: [f64; 2],
        mut end: [f64; 2],
    ) -> (usize, [f64; 2]) {
        let bounds = |i: usize| {
            let o = &self.state.outputs[i];
            let p = o.current_location();
            let s = o.current_mode().expect("output has a current mode").size;
            (
                [f64::from(p.x), f64::from(p.y)],
                [f64::from(s.w), f64::from(s.h)],
            )
        };
        loop {
            let (origin, size) = bounds(index);
            let exit = |a: usize| {
                let d = end[a] - start[a];
                if d > 0. && end[a] >= size[a] {
                    (size[a] - start[a]) / d
                } else if d < 0. && end[a] < 0. {
                    -start[a] / d
                } else {
                    f64::INFINITY
                }
            };
            let a = usize::from(exit(1) < exit(0));
            let t = exit(a);
            if !t.is_finite() {
                break;
            }
            let b = 1 - a;
            let forward = end[a] >= size[a];
            let edge = origin[a] + if forward { size[a] } else { 0. };
            let cross = origin[b] + start[b] + t * (end[b] - start[b]);
            let Some((next, offset)) =
                self.state
                    .output_globals
                    .iter()
                    .enumerate()
                    .find_map(|(i, g)| {
                        g.as_ref()?;
                        let (p, s) = bounds(i);
                        let other = p[a] + if forward { 0. } else { s[a] };
                        (edge == other && p[b] <= cross && cross < p[b] + s[b]).then_some((i, p))
                    })
            else {
                break;
            };
            start[a] = edge - offset[a];
            start[b] = cross - offset[b];
            end = [0, 1].map(|axis| end[axis] + (origin[axis] - offset[axis]));
            index = next;
        }
        (index, end)
    }
}

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn can_view(client: Client, _: &()) -> bool {
        access(&client).is_none()
    }
    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        _: &Client,
        id: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        let mut binding = Binding {
            manager: init.init(id, ()),
            heads: HashMap::new(),
        };
        for (i, global) in state.output_globals.iter().enumerate() {
            if global.is_some() {
                binding.add(display, i, &state.outputs[i]);
            }
        }
        binding.manager.done(state.layout.serial);
        state.layout.clients.push(binding);
    }
}

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        manager: &Manager,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match request {
            manager::Request::Stop => manager.finished(),
            manager::Request::CreateConfiguration { id, serial } => {
                init.init(
                    id,
                    Mutex::new(Proposal {
                        serial,
                        ..Default::default()
                    }),
                );
            }
            _ => unreachable!(),
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, manager: &Manager, _: &()) {
        state.layout.clients.retain(|b| &b.manager != manager);
    }
}

type OutputKey = (usize, Output);
smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [Head: OutputKey] => Ignore);
smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [Mode: Output] => Ignore);
struct Ignore;
impl<I: Resource, D> Dispatch<I, D, ProtocolState> for Ignore {
    fn request(
        _: &mut ProtocolState,
        _: &Client,
        _: &I,
        _: I::Request,
        _: &D,
        _: &DisplayHandle,
        _: &mut DataInit<'_, ProtocolState>,
    ) {
    }
}

#[derive(Default)]
struct Proposal {
    serial: u32,
    used: bool,
    heads: HashMap<usize, Change>,
}

struct Change {
    id: Option<ObjectId>,
    output: Output,
    position: Option<(i32, i32)>,
    mode: bool,
    transform: bool,
    scale: bool,
    supported: bool,
}

impl Dispatch<Config, Mutex<Proposal>> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        config: &Config,
        request: config::Request,
        data: &Mutex<Proposal>,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use config::Request::*;
        let mut p = data.lock().expect("shared state mutex is not poisoned");
        if matches!(request, Destroy) {
            for id in p.heads.values().filter_map(|h| h.id.as_ref()) {
                let _ = dh.backend_handle().destroy_object::<Self>(id);
            }
            return;
        }
        if p.used {
            if let EnableHead { id, .. } = request {
                init.init(id, (config.clone(), 0));
            }
            config.post_error(
                config::Error::AlreadyUsed,
                "configuration already submitted",
            );
            return;
        }
        match request {
            EnableHead { ref head, .. } | DisableHead { ref head } => {
                let (i, output) = head
                    .data::<OutputKey>()
                    .expect("head carries its output key")
                    .clone();
                let id = if let EnableHead { id, .. } = request {
                    Some(init.init(id, (config.clone(), i)).id())
                } else {
                    None
                };
                let change = Change {
                    id,
                    output,
                    position: None,
                    mode: false,
                    transform: false,
                    scale: false,
                    supported: true,
                };
                if p.heads.insert(i, change).is_some() {
                    config.post_error(config::Error::AlreadyConfiguredHead, "duplicate head");
                }
            }
            Apply | Test => {
                p.used = true;
                if p.serial != state.layout.serial
                    || p.heads.iter().any(|(&i, h)| {
                        state.output_globals[i].is_none() || state.outputs[i] != h.output
                    })
                {
                    config.cancelled();
                } else if p.heads.len() != state.output_globals.iter().flatten().count() {
                    config.post_error(config::Error::UnconfiguredHead, "missing head");
                } else if state.lock.is_some()
                    || p.heads.values().any(|h| h.id.is_none() || !h.supported)
                {
                    config.failed();
                } else if matches!(request, Test) {
                    config.succeeded();
                } else if let Err(err) = state.layout.save(&p.heads) {
                    eprintln!("Axial: cannot save output positions: {err}");
                    config.failed();
                } else {
                    config.succeeded();
                    state.apply_positions(&p.heads);
                }
            }
            _ => unreachable!(),
        }
    }
}

impl Dispatch<Settings, (Config, usize)> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        head: &Settings,
        request: prop::Request,
        (config, i): &(Config, usize),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use prop::Request::*;
        let mut p = config
            .data::<Mutex<Proposal>>()
            .expect("shared state mutex is not poisoned")
            .lock()
            .expect("shared state mutex is not poisoned");
        if p.used {
            config.post_error(
                config::Error::AlreadyUsed,
                "configuration already submitted",
            );
            return;
        }
        let h = p
            .heads
            .get_mut(i)
            .expect("proposal contains the requested head");
        let duplicate = match request {
            SetPosition { x, y } => h.position.replace((x, y)).is_some(),
            SetMode { mode } => {
                if mode.data::<Output>() != Some(&h.output) {
                    head.post_error(prop::Error::InvalidMode, "mode belongs to another head");
                }
                std::mem::replace(&mut h.mode, true)
            }
            SetCustomMode {
                width,
                height,
                refresh,
            } => {
                if width <= 0 || height <= 0 || refresh < 0 {
                    head.post_error(
                        prop::Error::InvalidCustomMode,
                        "invalid dimensions or refresh",
                    );
                }
                let m = h.output.current_mode().expect("output has a current mode");
                h.supported &= (width, height) == (m.size.w, m.size.h)
                    && (refresh == 0 || refresh == m.refresh);
                std::mem::replace(&mut h.mode, true)
            }
            SetTransform { transform } => {
                if matches!(transform, WEnum::Unknown(_)) {
                    head.post_error(prop::Error::InvalidTransform, "unknown transform");
                }
                h.supported &= transform == WEnum::Value(Transform::Normal);
                std::mem::replace(&mut h.transform, true)
            }
            SetScale { scale } => {
                if scale <= 0. {
                    head.post_error(prop::Error::InvalidScale, "invalid scale");
                }
                h.supported &= scale == 1.;
                std::mem::replace(&mut h.scale, true)
            }
            _ => unreachable!(),
        };
        if duplicate {
            head.post_error(prop::Error::AlreadySet, "duplicate property");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutputMode;

    #[test]
    fn pointer_crosses_only_shared_edges_and_layout_survives_reconnect() {
        let mode = OutputMode {
            width: 100,
            height: 80,
            refresh_millihz: 60000,
        };
        let mut wl = WaylandControl::new(
            "DP-5-Viewport",
            mode,
            &Default::default(),
            Default::default(),
        )
        .expect("test Wayland control initializes");
        wl.add_output("DP-6-Viewport", mode)
            .expect("test Wayland control initializes");
        wl.state.outputs[1].change_current_state(None, None, None, Some((-50, -80).into()));
        let above = |wl: &WaylandControl| wl.pointer_output(0, [10., 1.], [10., -5.]);
        assert_eq!(above(&wl), (1, [60., 75.]));
        assert_eq!(wl.pointer_output(0, [90., 1.], [90., -5.]).0, 0);
        assert_eq!(wl.pointer_output(1, [60., 79.], [60., 82.]), (0, [10., 2.]));
        wl.disconnect_output(1);
        assert_eq!(above(&wl).0, 0);
        wl.reconnect_output(1, mode)
            .expect("test output reconnects");
        assert_eq!(above(&wl), (1, [60., 75.]));
    }
}
