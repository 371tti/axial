use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use axial_management::BlurMode;
use axial_renderer::{
    DmabufInfo, ImportedTexture, Renderer, TextureFormat, TextureRef, is_device_lost,
};
use axial_wl::{BufferUpdate, CaptureSource, ShmFormat, SurfaceCommit, Toplevel, WaylandControl};
use smithay::{
    backend::allocator::{
        Buffer,
        dmabuf::{Dmabuf, WeakDmabuf},
    },
    desktop::LayerSurface,
    input::pointer::CursorImageStatus,
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    wayland::{
        compositor::with_states,
        shell::xdg::{SurfaceCachedState, XdgToplevelSurfaceData},
    },
};

use crate::{Result, WindowSnapshot};
use axial_core::{Event, SurfaceBounds, WindowId};

bitflags::bitflags! {
    #[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Damage: u16 {
        const SURFACE = 1;
        const WM = 2;
        const CURSOR = 4;
        const ANIMATION = 8;
        const CALLBACK = 16;
        const CAPTURE = 32;
        const OUTPUT = 64;
        // Topology changes may have no surviving surface to identify the root.
        const TREE = 128;
        const INPUT = 256;
    }
}

mod cursor;
mod style;
pub(super) use cursor::Cursors;
pub(super) use style::{ViewStyle, ViewportIcon};

struct Process(Option<u32>, Option<std::path::PathBuf>);

pub(super) fn executable(root: &WlSurface) -> Option<String> {
    with_states(root, |states| {
        let path = states.data_map.get::<Process>()?.1.as_ref()?;
        path.to_str().map(str::to_owned)
    })
}

pub struct DesktopView<'a> {
    desktop: &'a Desktop,
    pub output_size: [u32; 2],
    pub viewport: usize,
    pub seat: usize,
    pub focused_window: Option<WindowId>,
    control: &'a WaylandControl,
}

impl DesktopView<'_> {
    pub(crate) fn window_list(
        &self,
        wm: &impl axial_wm::WindowManager<Snapshot>,
    ) -> axial_management::control::Windows {
        axial_management::control::Windows {
            view: wm.viewport(self.viewport),
            grid: wm.grid(),
            windows: wm
                .placements()
                .filter_map(|(id, rect, minimized)| self.window_summary(id, rect, minimized))
                .collect(),
        }
    }

    fn window_summary(
        &self,
        id: WindowId,
        rect: axial_management::Rect,
        minimized: bool,
    ) -> Option<axial_management::control::Window> {
        let top = self.mapped_toplevel(id)?;
        let (title, app) = top.metadata();
        Some(axial_management::control::Window {
            id: id.get(),
            app,
            title,
            rect,
            minimized,
            limits: Self::limits(top),
        })
    }

    fn mapped_toplevel(&self, id: WindowId) -> Option<&Toplevel> {
        self.desktop
            .windows
            .get(&id)
            .filter(|top| self.desktop.mapped(top.wl_surface()))
    }

    fn parent_of(&self, top: &Toplevel) -> Option<(WindowId, bool)> {
        if let Toplevel::X11(_, x) = top {
            let parent = x.is_transient_for()?;
            return Some((*self.desktop.x11_ids.get(&parent)?, x.is_modal()));
        }
        with_states(top.wl_surface(), |states| {
            let role = states
                .data_map
                .get::<XdgToplevelSurfaceData>()?
                .lock()
                .expect("XDG toplevel lock poisoned while resolving the transient parent");
            Some((
                self.desktop.id(role.parent.as_ref()?)?,
                role.dialog_hint == smithay::wayland::shell::xdg::dialog::ToplevelDialogHint::Modal,
            ))
        })
    }

    fn limits(top: &Toplevel) -> axial_management::SizeLimits {
        let (min, max, limit) = match top {
            Toplevel::X11(_, x) => (
                x.min_size().or_else(|| x.base_size()).unwrap_or_default(),
                x.max_size().unwrap_or_default(),
                i32::from(u16::MAX),
            ),
            Toplevel::Wayland(top) => with_states(top.wl_surface(), |states| {
                let mut cached = states.cached_state.get::<SurfaceCachedState>();
                let attrs = cached.current();
                (attrs.min_size, attrs.max_size, i32::MAX)
            }),
        };
        let min = [min.w, min.h].map(|n| n.clamp(1, limit) as u32);
        let max = [max.w, max.h].map(|n| if n <= 0 { limit } else { n.min(limit) } as u32);
        axial_management::SizeLimits {
            min,
            max: [max[0].max(min[0]), max[1].max(min[1])],
        }
    }
}

impl axial_wm::DesktopView for DesktopView<'_> {
    type Snapshot = Snapshot;

    fn output_size(&self) -> [u32; 2] {
        self.output_size
    }

    fn viewport(&self) -> usize {
        self.viewport
    }

    fn seat(&self) -> usize {
        self.seat
    }

    fn focused_window(&self) -> Option<WindowId> {
        self.focused_window
    }

    fn can_focus(&self, id: WindowId) -> bool {
        self.desktop
            .windows
            .get(&id)
            .is_some_and(|top| self.control.can_claim_input(top.wl_surface()))
    }

    fn can_restore_focus(&self, id: WindowId) -> bool {
        self.control
            .can_restore_input(self.desktop.windows[&id].wl_surface())
    }

    fn viewport_color(&self) -> [f32; 3] {
        self.desktop.views[&self.viewport].style.color
    }

    /// Freeze only the last drawn toplevel and its subsurfaces, never popup or input state.
    fn take_window_snapshot(&self, id: WindowId) -> Option<WindowSnapshot> {
        let mut parts = Vec::new();
        for surface in self
            .desktop
            .detached
            .iter()
            .chain(self.desktop.surfaces.values())
        {
            let Some(part) = surface.drawn.get().filter(|p| p.window == id) else {
                continue;
            };
            surface.drawn.set(None);
            parts.push(SnapshotPart {
                placement: part,
                texture: surface.texture.clone(),
                opacity: surface.opacity,
                uv: surface.uv,
                size: surface.size,
            });
        }
        parts.sort_unstable_by_key(|p| p.placement.order);
        let geometry = parts.first()?.placement.geometry;
        Some(WindowSnapshot {
            geometry,
            payload: Snapshot {
                parts: parts.into(),
            },
        })
    }

    /// Resolve process and parent details only for WMC.
    fn management_window(&self, id: WindowId) -> Option<axial_management::Window> {
        let top = self.mapped_toplevel(id)?;
        let (title, app) = top.metadata();
        let (tag, pid, process) = with_states(top.wl_surface(), |states| {
            let tag = states
                .data_map
                .get::<smithay::wayland::xdg_toplevel_tag::XdgToplevelTagSurfaceData>()
                .and_then(|data| data.tag())
                .map_or_else(String::new, |tag| tag.to_string());
            // Credentials belong to the connection. Resolve its executable once per surface.
            let meta = states.data_map.get_or_insert(|| {
                let pid = top.pid(&self.control.display_handle());
                Process(
                    pid,
                    pid.and_then(|pid| std::fs::read_link(format!("/proc/{pid}/exe")).ok()),
                )
            });
            let name = meta
                .1
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            (tag, meta.0, name)
        });
        let name = [app.rsplit('/').next().unwrap_or_default(), &title, &process]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("Window")
            .to_owned();
        let parent = self.parent_of(top).map(|(id, modal)| (id.get(), modal));
        Some(axial_management::Window {
            id: id.get(),
            name,
            title,
            app,
            process,
            pid,
            parent,
            kind: if parent.is_some_and(|(_, modal)| modal) {
                "dialog"
            } else {
                "normal"
            }
            .into(),
            tag,
            limits: Self::limits(top),
            ..Default::default()
        })
    }

    fn other_viewports(&self) -> impl Iterator<Item = usize> + '_ {
        self.desktop.views.iter().filter_map(|(&id, view)| {
            (id != self.viewport
                && view
                    .source
                    .physical()
                    .is_none_or(|i| self.desktop.outputs[i].connected))
            .then_some(id)
        })
    }

    fn mapped_windows(&self) -> impl Iterator<Item = (WindowId, SurfaceBounds)> {
        self.desktop
            .windows
            .keys()
            .filter_map(|&id| Some((id, self.window_geometry(id)?)))
    }

    fn window_geometry(&self, id: WindowId) -> Option<SurfaceBounds> {
        self.desktop
            .geometry(self.desktop.windows.get(&id)?.wl_surface())
    }

    fn is_mapped(&self, id: WindowId) -> bool {
        self.mapped_toplevel(id).is_some()
    }

    /// XDG parent relationships can span clients through xdg-foreign.
    fn parent(&self, id: WindowId) -> Option<(WindowId, bool)> {
        self.parent_of(self.desktop.windows.get(&id)?)
    }

    /// X11 dimensions are 16-bit. Both protocols use zero for an unset maximum.
    fn size_limits(&self, id: WindowId) -> Option<axial_management::SizeLimits> {
        self.desktop.windows.get(&id).map(Self::limits)
    }

    /// A size change is pending through ACK until commit. A focus-only
    /// configure must not stretch a client that chose a smaller geometry.
    fn configured_size(&self, id: WindowId) -> Option<[u32; 2]> {
        let top = self.desktop.windows.get(&id)?;
        let toplevel = match top {
            Toplevel::Wayland(t) => t,
            Toplevel::X11(_, x) => {
                let size = x.last_configure().size;
                return Some([size.w as u32, size.h as u32]);
            }
        };
        let committed = toplevel.with_committed_state(|state| state.and_then(|s| s.size));
        with_states(top.wl_surface(), |states| {
            let xdg = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .expect("XDG pending size lookup requires toplevel role data")
                .lock()
                .expect("XDG toplevel lock poisoned while reading the pending configure size");
            let size = xdg.current_server_state().size?;
            (Some(size) != committed).then_some([size.w as u32, size.h as u32])
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct DrawnSurface {
    pub window: WindowId,
    pub geometry: SurfaceBounds,
    pub offset: [i64; 2],
    pub order: usize,
}

#[derive(Clone)]
pub struct Snapshot {
    pub(super) parts: Rc<[SnapshotPart]>,
}

pub(super) struct SnapshotPart {
    pub placement: DrawnSurface,
    pub texture: TextureRef,
    pub opacity: f32,
    pub uv: [[f32; 2]; 4],
    pub size: [u32; 2],
}

pub(super) struct Surface {
    pub drawn: Cell<Option<DrawnSurface>>,
    pub texture: TextureRef,
    pub opacity: f32,
    pub opaque: Option<Rc<[[f32; 4]]>>,
    pub blur: Vec<[f32; 4]>,
    pub size: [u32; 2],
    pub uv: [[f32; 2]; 4],
    pub origin: [i32; 2],
}

pub(super) struct Viewport {
    source: CaptureSource,
    pub priority: Option<i32>,
    pub stats: crate::stats::Stats,
    pub reasons: Damage,
    pub scene: crate::draw::Scene,
    pub layer_placements: Vec<(LayerSurface, [i32; 2])>,
    pub name: String,
    pub icon: ViewportIcon,
    pub style: ViewStyle,
    pub size: [u32; 2],
}

impl Viewport {
    pub fn source(&self) -> CaptureSource {
        self.source
    }

    pub fn exclusive_layer(&self, seat: usize) -> Option<WlSurface> {
        use smithay::wayland::shell::wlr_layer::KeyboardInteractivity;
        self.layer_placements
            .iter()
            .rev()
            .find(|(layer, _)| {
                layer.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                    && axial_wl::accepts_layer_input(layer.wl_surface(), seat)
            })
            .map(|(layer, _)| layer.wl_surface().clone())
    }

    pub fn focusable_layer(&self, root: &WlSurface, seat: usize) -> bool {
        axial_wl::accepts_layer_input(root, seat)
            && self
                .layer_placements
                .iter()
                .any(|(layer, _)| layer.wl_surface() == root && layer.can_receive_keyboard_focus())
    }
}

pub(super) struct DisplayBinding {
    pub viewport: usize,
    pub connected: bool,
}

/// WMC overrides never replace the regions committed by Wayland clients.
pub(super) struct BlurSettings {
    pub enabled: bool,
    pub radius: u16,
    pub windows: HashMap<WindowId, BlurMode>,
}

impl BlurSettings {
    const DEFAULT_RADIUS: u16 = 32;

    pub fn set(&mut self, window: Option<WindowId>, mode: BlurMode) {
        if let Some(id) = window {
            if mode == BlurMode::Auto {
                self.windows.remove(&id);
            } else {
                self.windows.insert(id, mode);
            }
            return;
        }
        self.enabled = mode != BlurMode::Off;
        match mode {
            BlurMode::Auto => self.radius = Self::DEFAULT_RADIUS,
            BlurMode::Radius(radius) => self.radius = radius,
            BlurMode::On | BlurMode::Off => {}
        }
    }

    pub fn forced_radius(&self, id: WindowId) -> Option<u16> {
        match self.windows.get(&id)? {
            BlurMode::On => Some(self.radius),
            BlurMode::Radius(radius) => Some(*radius),
            _ => None,
        }
    }
}

pub(super) struct Desktop {
    pub views: BTreeMap<usize, Viewport>,
    next_view: usize,
    pub outputs: Vec<DisplayBinding>,
    pub thumbnail_fps: Option<u8>,
    pub active: usize,
    windows: HashMap<WindowId, Toplevel>,
    roots: HashMap<WlSurface, WindowId>,
    x11_ids: HashMap<u32, WindowId>,
    pub x11_popups: Vec<(WlSurface, WlSurface, [i64; 2])>,
    pub blur: BlurSettings,
    pub window_priorities: HashMap<WindowId, i32>,
    pub imports: HashMap<WeakDmabuf, ImportedTexture>,
    next_id: u64,
    pub surfaces: HashMap<WlSurface, Surface>,
    // Destroy and detach can precede the WM notification in the same dispatch.
    pub detached: Vec<Surface>,
    pub size: [u32; 2],
    pub pointer: [f64; 2],
    pub cursor: CursorImageStatus,
    pub local_cursors: Cursors,
    pub dirty: Damage,
    pub changed: std::collections::HashSet<WlSurface>,
}

impl Desktop {
    pub fn new(
        name: String,
        size: [u32; 2],
        icon: ViewportIcon,
        renderer: &Renderer,
        style: (&str, axial_management::Palette),
    ) -> Result<Self> {
        let mut desktop = Self {
            next_view: 0,
            views: BTreeMap::new(),
            outputs: Vec::new(),
            thumbnail_fps: None,
            active: 0,
            windows: HashMap::new(),
            roots: HashMap::new(),
            x11_ids: HashMap::new(),
            window_priorities: HashMap::new(),
            blur: BlurSettings {
                enabled: true,
                radius: BlurSettings::DEFAULT_RADIUS,
                windows: HashMap::new(),
            },
            imports: HashMap::new(),
            x11_popups: Vec::new(),
            next_id: 0,
            surfaces: HashMap::new(),
            detached: Vec::new(),
            size,
            pointer: size.map(|p| f64::from(p) / 2.0),
            cursor: CursorImageStatus::default_named(),
            local_cursors: Cursors::new(renderer, [0; 3], [255; 3])?,
            dirty: Damage::OUTPUT,
            changed: Default::default(),
        };
        let primary = desktop.prepare_viewport(renderer, name, size, icon, style)?;
        desktop.insert_output(primary);
        Ok(desktop)
    }

    pub fn output_for(&self, viewport: usize) -> Option<usize> {
        self.views.get(&viewport)?.source.physical()
    }

    pub fn capture_source(&self, viewport: usize) -> CaptureSource {
        self.views[&viewport].source
    }

    pub fn viewport_mut(&mut self, id: usize) -> &mut Viewport {
        self.views
            .get_mut(&id)
            .unwrap_or_else(|| panic!("Desktop update references unregistered viewport {id}"))
    }

    pub fn view<'a>(&'a self, control: &'a WaylandControl) -> DesktopView<'a> {
        self.view_for(control, self.active)
    }

    pub(super) fn prepare_viewport(
        &self,
        renderer: &Renderer,
        name: String,
        size: [u32; 2],
        icon: ViewportIcon,
        style: (&str, axial_management::Palette),
    ) -> Result<Viewport> {
        Ok(Viewport {
            source: CaptureSource::Virtual(self.next_view),
            priority: None,
            style: ViewStyle::new(renderer, self.next_view, &name, icon, style)?,
            icon,
            stats: Default::default(),
            reasons: Damage::OUTPUT,
            scene: Default::default(),
            name,
            size,
            layer_placements: Vec::new(),
        })
    }

    // Output slots survive disconnect and reconnect. Virtual views can be
    // created between hotplugs, so a viewport ID is not an output index.
    pub fn insert_output(&mut self, mut view: Viewport) -> usize {
        view.source = CaptureSource::Physical(self.outputs.len());
        let viewport = self.insert_viewport(view);
        self.outputs.push(DisplayBinding {
            viewport,
            connected: true,
        });
        viewport
    }

    pub fn insert_viewport(&mut self, view: Viewport) -> usize {
        let id = self.next_view;
        self.views.insert(id, view);
        self.next_view += 1;
        self.dirty |= Damage::WM;
        id
    }

    pub fn viewport_id(&self, name: &str) -> Option<usize> {
        self.views
            .iter()
            .find_map(|(&id, v)| (v.name == name).then_some(id))
    }

    // WMC and Control may still list independent views while the session is locked.
    pub fn accessible_views(&self, locked: bool) -> impl Iterator<Item = (usize, &Viewport)> {
        self.views.iter().filter_map(move |(&id, view)| {
            (!locked || view.source.physical().is_none()).then_some((id, view))
        })
    }

    pub fn view_for<'a>(&'a self, control: &'a WaylandControl, id: usize) -> DesktopView<'a> {
        let view = &self.views[&id];
        let focused_window = control
            .keyboard_focus()
            .as_ref()
            .and_then(|surface| self.id(surface));
        DesktopView {
            desktop: self,
            output_size: view.size,
            viewport: id,
            seat: control.selected_seat(),
            focused_window,
            control,
        }
    }

    pub fn create(&mut self, top: Toplevel) -> Result<WindowId> {
        let id = if let Toplevel::X11(_, x) = &top
            && let Some(id) = x.user_data().get::<WindowId>()
        {
            *id
        } else {
            self.next_id = self.next_id.checked_add(1).ok_or("window IDs exhausted")?;
            let id = WindowId(self.next_id);
            if let Toplevel::X11(_, x) = &top {
                x.user_data().insert_if_missing(|| id);
            }
            id
        };
        if let Toplevel::X11(_, x) = &top {
            self.x11_ids.insert(x.window_id(), id);
        }
        let root = top.wl_surface().clone();
        // Xwayland can associate the same window with a new Wayland root.
        if let Some(old) = self.windows.insert(id, top) {
            self.roots.remove(old.wl_surface());
        }
        self.roots.insert(root, id);
        Ok(id)
    }

    pub fn remove_window(&mut self, root: &WlSurface) -> Option<WindowId> {
        let id = self.roots.remove(root)?;
        if let Toplevel::X11(_, x) = self
            .windows
            .remove(&id)
            .unwrap_or_else(|| panic!("Window root outlived its desktop entry for {id:?}"))
        {
            self.x11_ids.remove(&x.window_id());
        }
        self.x11_popups.retain(|(parent, _, _)| parent != root);
        self.blur.windows.remove(&id);
        self.window_priorities.remove(&id);
        self.dirty |= Damage::WM;
        Some(id)
    }

    pub fn windows(&self) -> &HashMap<WindowId, Toplevel> {
        &self.windows
    }

    pub fn mapped(&self, root: &WlSurface) -> bool {
        root.is_alive() && self.surfaces.contains_key(root)
    }

    pub fn owning_window(&self, surface: &WlSurface, control: &WaylandControl) -> Option<WindowId> {
        let root = axial_wl::root_surface(surface.clone());
        self.id(&root)
            .or_else(|| self.id(&control.xdg_popup_root(&root)?))
            .or_else(|| {
                let (parent, _, _) = self
                    .x11_popups
                    .iter()
                    .find(|(_, popup, _)| *popup == root)?;
                self.id(parent)
            })
    }

    pub fn id(&self, root: &WlSurface) -> Option<WindowId> {
        self.roots.get(root).copied()
    }

    pub fn toplevel(&self, id: WindowId) -> Result<&Toplevel> {
        self.windows
            .get(&id)
            .ok_or_else(|| "unknown window in WM action".into())
    }

    pub fn destroy_surface(&mut self, surface: &WlSurface) {
        if matches!(&self.cursor, CursorImageStatus::Surface(cursor) if cursor == surface) {
            self.cursor = CursorImageStatus::default_named();
            self.dirty |= Damage::CURSOR;
        }
        if self.detach(surface) {
            self.dirty |= Damage::TREE;
        }
    }

    fn detach(&mut self, surface: &WlSurface) -> bool {
        let Some(content) = self.surfaces.remove(surface) else {
            return false;
        };
        if content.drawn.get().is_some() {
            self.detached.push(content);
        }
        true
    }

    pub fn import(&mut self, renderer: &Renderer, buffer: Dmabuf) -> Result<()> {
        let size = buffer.size();
        let format = buffer.format();
        let image = renderer.import_dmabuf(DmabufInfo {
            size: [size.w as u32, size.h as u32],
            format: format.code as u32,
            modifier: format.modifier.into(),
            fd: buffer
                .handles()
                .next()
                .ok_or("DMA-BUF import requires a file descriptor for plane 0")?
                .try_clone_to_owned()?,
            offset: buffer
                .offsets()
                .next()
                .ok_or("DMA-BUF import requires an offset for plane 0")?,
            pitch: buffer
                .strides()
                .next()
                .ok_or("DMA-BUF import requires a stride for plane 0")?,
        })?;
        self.imports.insert(buffer.weak(), image);
        Ok(())
    }

    pub fn commit(
        &mut self,
        renderer: &Renderer,
        control: &mut WaylandControl,
        commit: SurfaceCommit,
        trace: Option<&mut crate::stats::Trace>,
    ) -> Result<Option<Event>> {
        if !commit.surface.is_alive() {
            return Ok(None);
        }
        let surface = commit.surface.clone();
        let was_mapped = self.surfaces.contains_key(&surface);
        let mapped = commit.size.is_some();
        let input_changed = commit.input_changed;
        // Measure the incoming texel rectangles before history, occlusion and
        // scaling. Only attachments carry independent buffer damage.
        let damage = (trace.is_some()
            && mapped
            && matches!(
                commit.buffer,
                BufferUpdate::Content(_) | BufferUpdate::Dmabuf(_)
            ))
        .then(|| {
            let pixels = commit
                .damage
                .iter()
                .map(|&r| axial_core::damage::Area(r).pixels())
                .sum::<u64>();
            (matches!(commit.buffer, BufferUpdate::Content(_)), pixels)
        });
        if let Err(error) = self.apply(renderer, commit) {
            if is_device_lost(error.as_ref()) {
                return Err(error);
            }
            // A partially applied synchronized subtree must never be drawn.
            control.reject(&surface, &error.to_string());
            return Ok(None);
        }
        if let (Some(csv), Some((shm, pixels))) = (trace, damage) {
            let texture = &self.surfaces[&surface].texture;
            let pixels = if pixels == 0 {
                texture.size().map(u64::from).into_iter().product()
            } else {
                pixels
            };
            csv.attachment(shm.then(|| texture.copied_bytes()), pixels)?;
        }
        let event = if was_mapped == mapped {
            None
        } else {
            self.id(&surface).map(if mapped {
                Event::WindowMapped
            } else {
                Event::WindowUnmapped
            })
        };
        self.changed.insert(surface);
        self.dirty |= Damage::SURFACE;
        if input_changed {
            self.dirty |= Damage::INPUT;
        }
        Ok(event)
    }

    fn apply(&mut self, renderer: &Renderer, commit: SurfaceCommit) -> Result<()> {
        let Some(size) = commit.size else {
            self.detach(&commit.surface);
            return Ok(());
        };
        let mut current = self.surfaces.get_mut(&commit.surface);
        let mut origin = current.as_deref().map_or([0; 2], |s| s.origin);
        if let Some(offset) = commit.delta {
            for (dst, add) in origin.iter_mut().zip([offset.x, offset.y]) {
                *dst = dst.checked_add(add).ok_or("surface offset overflow")?;
            }
        }
        let previous = current
            .as_deref_mut()
            .filter(|old| !commit.damage.is_empty() && old.size == size && old.uv == commit.uv)
            .map(|old| (&mut old.texture, commit.damage.as_slice()));
        let texture = match commit.buffer {
            BufferUpdate::Content(shm) => {
                let format = match shm.format {
                    ShmFormat::Argb8888 => TextureFormat::Argb8888Premultiplied,
                    ShmFormat::Xrgb8888 => TextureFormat::Xrgb8888,
                };
                renderer.upload_shm(shm.width, shm.height, format, previous, |area, dest| {
                    shm.copy_to(area, dest)
                })?
            }
            BufferUpdate::Dmabuf(attachment) => {
                let explicit = attachment.explicit_sync();
                self.imports
                    .get(&attachment.content.dmabuf.weak())
                    .ok_or("DMA-BUF import was rejected")?
                    .attach(attachment.into_lease(), explicit, previous)
            }
            BufferUpdate::Unchanged => current.ok_or("missing surface texture")?.texture.clone(),
            BufferUpdate::Detached => {
                unreachable!("Surface texture upload cannot have a size after buffer detachment")
            }
        };
        let opaque = (!commit.opaque.is_empty()).then(|| commit.opaque.into());
        self.surfaces.insert(
            commit.surface,
            Surface {
                drawn: Cell::default(),
                opacity: commit.opacity,
                opaque,
                blur: commit.blur,
                texture,
                size,
                uv: commit.uv,
                origin,
            },
        );
        Ok(())
    }
}

pub(crate) fn label(
    renderer: &Renderer,
    text: &str,
    (family, colors): (&str, axial_management::Palette),
) -> Result<TextureRef> {
    use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface};

    let metrics = Context::new(&ImageSurface::create(Format::ARgb32, 1, 1)?)?;
    metrics.select_font_face(family, FontSlant::Normal, FontWeight::Normal);
    metrics.set_font_size(15.);
    let font = metrics.scaled_font();
    let line_height = font.extents().height().ceil();
    let width = text
        .lines()
        .map(|line| {
            let e = font.text_extents(line);
            (e.x_bearing() + e.width()).max(e.x_advance())
        })
        .fold(0., f64::max)
        .ceil() as i32
        + 18;
    let height = line_height as i32 * text.lines().count() as i32 + 8;
    let mut image = ImageSurface::create(Format::ARgb32, width, height)?;
    {
        let ctx = Context::new(&image)?;
        ctx.set_scaled_font(&font);
        let [r, g, b] = colors.background;
        ctx.set_source_rgba(r, g, b, 0.94);
        ctx.paint()?;
        let [r, g, b] = colors.accent;
        ctx.set_source_rgb(r, g, b);
        ctx.rectangle(0., 0., 2., height.into());
        ctx.fill()?;
        let [r, g, b] = colors.text;
        ctx.set_source_rgb(r, g, b);
        let baseline = 4. + font.extents().ascent().ceil();
        for (i, line) in text.lines().enumerate() {
            ctx.move_to(10., baseline + line_height * i as f64);
            ctx.show_text(line)?;
        }
    }
    renderer.upload_texture(
        width as u32,
        height as u32,
        TextureFormat::Argb8888Premultiplied,
        &image.data()?,
    )
}
