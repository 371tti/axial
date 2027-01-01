use super::{
    PhysicalOutput, ProtocolState, WaylandControl, output::connected, preview::Editor,
    screencopy::access,
};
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
    utils::Transform as Orientation,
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
    placements: BTreeMap<String, Placement>,
    defaults: BTreeMap<String, Orientation>,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Placement {
    x: i32,
    y: i32,
    #[serde(default, with = "rotation")]
    transform: Orientation,
}

impl Placement {
    fn current(output: &Output) -> Self {
        let (x, y) = output.current_location().into();
        Self {
            x,
            y,
            transform: output.current_transform(),
        }
    }
}

mod rotation {
    use super::*;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn parse(value: u32) -> Option<Orientation> {
        match value {
            0 => Some(Orientation::Normal),
            1 => Some(Orientation::_90),
            2 => Some(Orientation::_180),
            3 => Some(Orientation::_270),
            _ => None,
        }
    }

    pub fn serialize<S: Serializer>(t: &Orientation, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(Transform::from(*t) as u32)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Orientation, D::Error> {
        parse(u32::deserialize(d)?)
            .ok_or_else(|| serde::de::Error::custom("invalid output transform"))
    }
}

pub(super) fn logical_size(output: &Output) -> smithay::utils::Size<i32, smithay::utils::Physical> {
    let mode = output
        .current_mode()
        .expect("logical output size requires an active display mode");
    output.current_transform().transform_size(mode.size)
}

impl Layout {
    pub(super) fn position(&self, name: &str) -> Option<(i32, i32)> {
        self.placements.get(name).map(|p| (p.x, p.y))
    }

    pub(super) fn orientation(&self, name: &str) -> Orientation {
        self.placements
            .get(name)
            .map(|p| p.transform)
            .or_else(|| self.defaults.get(name).copied())
            .unwrap_or_default()
    }

    pub(super) fn save(
        &mut self,
        outputs: &[PhysicalOutput],
        heads: &[(usize, Placement)],
    ) -> io::Result<()> {
        // Keep disconnected connectors and persist all changes atomically.
        let mut next = self.placements.clone();
        for &(index, placement) in heads {
            next.insert(outputs[index].monitor.name(), placement);
        }
        if next == self.placements {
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
        self.placements = next;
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
        let current = output
            .current_mode()
            .expect("cannot advertise an output head without a current mode");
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
        head.transform(output.current_transform().into());
        head.scale(1.);
        self.heads.insert(i, (head, mode));
    }
}

impl ProtocolState {
    pub(super) fn apply_layout(&mut self, heads: &[(usize, Placement)]) {
        let mut changed = false;
        for &(i, p) in heads {
            let output = self.outputs[i].monitor.clone();
            let position = (output.current_location() != (p.x, p.y).into()).then_some((p.x, p.y));
            let transform = (p.transform != output.current_transform()).then_some(p.transform);
            if position.is_none() && transform.is_none() {
                continue;
            }
            output.change_current_state(None, transform, None, position.map(Into::into));
            if transform.is_some() {
                smithay::desktop::layer_map_for_output(&output).arrange();
                self.events.push_back(super::WlEvent::LayersChanged);
                let source = super::CaptureSource::Physical(i);
                self.stop_source(source);
                self.publish_capture(source);
            }
            for b in &self.layout.clients {
                let head = &b.heads[&i].0;
                if head.is_alive() {
                    if let Some((x, y)) = position {
                        head.position(x, y);
                    }
                    if let Some(t) = transform {
                        head.transform(t.into());
                    }
                }
            }
            changed = true;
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
            if let Some(monitor) = self.outputs[i].connected() {
                binding.add(&self.display, i, monitor);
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
    pub fn output_refresh_millihz(&self, i: usize) -> u32 {
        self.state.outputs[i]
            .monitor
            .current_mode()
            .expect("output refresh query requires a configured mode")
            .refresh as u32
    }

    pub fn output_transform(&self, i: usize) -> Orientation {
        self.state.outputs[i].monitor.current_transform()
    }

    pub fn initial_transform(&self, name: &str) -> Orientation {
        self.state.layout.orientation(name)
    }

    pub fn enable_output_management(
        &mut self,
        path: PathBuf,
        defaults: BTreeMap<String, Orientation>,
    ) {
        let layout = &mut self.state.layout;
        match fs::read(&path).and_then(|data| Ok(serde_json::from_slice(&data)?)) {
            Ok(placements) => layout.placements = placements,
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(err) => eprintln!("Axial: cannot load {}: {err}", path.display()),
        }
        layout.path = Some(path);
        layout.defaults = defaults;
        for connector in &self.state.outputs {
            let output = &connector.monitor;
            let name = output.name();
            output.change_current_state(
                None,
                Some(layout.orientation(&name)),
                None,
                layout.position(&name).map(Into::into),
            );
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
            let o = &self.state.outputs[i].monitor;
            let p = o.current_location();
            let s = logical_size(o);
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
            let Some((next, offset)) = connected(&self.state.outputs).find_map(|(i, _)| {
                let (p, s) = bounds(i);
                let other = p[a] + if forward { 0. } else { s[a] };
                (edge == other && p[b] <= cross && cross < p[b] + s[b]).then_some((i, p))
            }) else {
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
        for (i, monitor) in connected(&state.outputs) {
            binding.add(display, i, monitor);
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
            _ => unreachable!("unhandled zwlr_output_manager_v1 request"),
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, manager: &Manager, _: &()) {
        state.layout.clients.retain(|b| &b.manager != manager);
    }
}

type OutputKey = (usize, Output);
smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [Head: OutputKey] => super::Ignore);
smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [Mode: Output] => super::Ignore);
#[derive(Default)]
pub(super) struct Proposal {
    serial: u32,
    used: bool,
    heads: HashMap<usize, Change>,
    pub(super) preview: Option<Editor>,
}

struct Change {
    id: Option<ObjectId>,
    output: Output,
    position: Option<(i32, i32)>,
    mode: bool,
    transform: Option<Orientation>,
    scale: bool,
    unsupported: Option<&'static str>,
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
        let mut p = data
            .lock()
            .expect("output proposal lock poisoned while handling a configuration request");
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
                    .expect("output configuration references a head without an output key")
                    .clone();
                let id = if let EnableHead { id, .. } = request {
                    Some(init.init(id, (config.clone(), i)).id())
                } else {
                    None
                };
                let change = Change {
                    unsupported: id.is_none().then_some("disabling an output"),
                    id,
                    output,
                    position: None,
                    mode: false,
                    transform: None,
                    scale: false,
                };
                if p.heads.insert(i, change).is_some() {
                    config.post_error(config::Error::AlreadyConfiguredHead, "duplicate head");
                }
            }
            Apply | Test => {
                p.used = true;
                if p.serial != state.layout.serial
                    || p.heads
                        .iter()
                        .any(|(&i, h)| state.outputs[i].connected() != Some(&h.output))
                {
                    config.cancelled();
                } else if p.heads.len() != connected(&state.outputs).count() {
                    config.post_error(config::Error::UnconfiguredHead, "missing head");
                } else if state.lock.is_some() {
                    config.failed();
                } else if let Some((name, reason)) = p
                    .heads
                    .values()
                    .find_map(|h| h.unsupported.map(|reason| (h.output.name(), reason)))
                {
                    eprintln!("Axial: rejected layout for {name}: {reason} is unsupported");
                    config.failed();
                } else if matches!(request, Test) {
                    config.succeeded();
                } else if state.preview.blocks_layout(p.preview.is_some()) {
                    config.failed();
                } else {
                    let after: Vec<_> = p
                        .heads
                        .iter()
                        .map(|(&i, h)| {
                            let mut placement = Placement::current(&h.output);
                            if let Some(pos) = h.position {
                                (placement.x, placement.y) = pos;
                            }
                            if let Some(t) = h.transform {
                                placement.transform = t;
                            }
                            (i, placement)
                        })
                        .collect();
                    if let Some(owner) = p.preview.take() {
                        if !owner.is_alive() {
                            config.failed();
                            return;
                        }
                        let before = after
                            .iter()
                            .map(|&(i, _)| (i, Placement::current(&state.outputs[i].monitor)))
                            .collect();
                        state.apply_layout(&after);
                        state.preview.start_layout(owner, before, after);
                    } else {
                        if let Err(err) = state.layout.save(&state.outputs, &after) {
                            eprintln!("Axial: cannot save display layout: {err}");
                            config.failed();
                            return;
                        }
                        state.apply_layout(&after);
                    }
                    config.succeeded();
                }
            }
            _ => unreachable!("unhandled zwlr_output_configuration_v1 request"),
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
            .expect("output head settings have no parent configuration data")
            .lock()
            .expect("output proposal lock poisoned while setting head properties");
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
            .expect("enabled head is missing from its output proposal");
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
                let m = h
                    .output
                    .current_mode()
                    .expect("custom mode validation requires the head's current mode");
                // Clients may round the displayed rate to hundredths of a Hz.
                if (width, height) != (m.size.w, m.size.h) {
                    h.unsupported = Some("changing resolution");
                } else if refresh != 0 && refresh.abs_diff(m.refresh) > 5 {
                    h.unsupported = Some("changing refresh rate");
                }
                std::mem::replace(&mut h.mode, true)
            }
            SetTransform { transform } => {
                if matches!(transform, WEnum::Unknown(_)) {
                    head.post_error(prop::Error::InvalidTransform, "unknown transform");
                }
                let Some(orientation) = rotation::parse(u32::from(transform)) else {
                    h.unsupported = Some("a reflected transform");
                    return;
                };
                h.transform.replace(orientation).is_some()
            }
            SetScale { scale } => {
                if scale <= 0. {
                    head.post_error(prop::Error::InvalidScale, "invalid scale");
                }
                if scale != 1. {
                    h.unsupported = Some("changing scale");
                }
                std::mem::replace(&mut h.scale, true)
            }
            _ => unreachable!("unhandled zwlr_output_configuration_head_v1 request"),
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
        let mode = OutputMode::new(100, 80, 60000);
        let mut wl = WaylandControl::new(
            "DP-5-Viewport",
            mode,
            &Default::default(),
            Default::default(),
            "seat0",
        )
        .expect("test Wayland control initializes");
        wl.add_output("DP-6-Viewport", mode)
            .expect("test Wayland control initializes");
        wl.state.outputs[1]
            .monitor
            .change_current_state(None, None, None, Some((-50, -80).into()));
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
