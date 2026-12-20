use crate::stats::Damage;
use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use axial_renderer::{
    DmabufInfo, ImportedTexture, Renderer, TextureFormat, TextureRef, is_device_lost,
};
use axial_wl::{BufferUpdate, CaptureSource, ShmFormat, SurfaceCommit, WaylandControl};
use smithay::{
    backend::allocator::{
        Buffer,
        dmabuf::{Dmabuf, WeakDmabuf},
    },
    desktop::LayerSurface,
    input::pointer::CursorImageStatus,
    reexports::wayland_server::{DisplayHandle, Resource, protocol::wl_surface::WlSurface},
    wayland::{
        compositor::with_states,
        shell::xdg::{SurfaceCachedState, ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use crate::{Event, Result, WindowId, WindowView};

mod cursor;

pub struct DesktopView<'a> {
    desktop: &'a Desktop,
    pub output_size: [u32; 2],
    pub viewport: usize,
    pub seat: usize,
    pub focused_window: Option<WindowId>,
    /// Keyboard focus of the Seats assigned to this Viewport, for rendering only.
    pub viewport_focus: Vec<WindowId>,
    display: DisplayHandle,
}

impl DesktopView<'_> {
    /// Freeze only the last drawn toplevel and its subsurfaces, never popup or input state.
    pub fn take_window_snapshot(&self, id: WindowId) -> Option<WindowSnapshot> {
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
        let size = parts.first()?.placement.geometry;
        Some(WindowSnapshot {
            size,
            parts: parts.into(),
        })
    }

    /// Metadata exposed to window management clients.
    pub fn management_window(&self, id: WindowId) -> Option<axial_management::Window> {
        let top = self.desktop.windows.get(&id)?;
        let (title, app) = with_states(top.wl_surface(), |states| {
            let attrs = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .expect("Wayland surface has its XDG toplevel state")
                .lock()
                .expect("Wayland surface state lock is not poisoned");
            (
                attrs.title.clone().unwrap_or_default(),
                attrs.app_id.clone().unwrap_or_default(),
            )
        });
        let tag = with_states(top.wl_surface(), |states| {
            states
                .data_map
                .get::<smithay::wayland::xdg_toplevel_tag::XdgToplevelTagSurfaceData>()
                .and_then(|data| data.tag())
                .map_or_else(String::new, |tag| tag.to_string())
        });
        // Credentials belong to the connection. Resolve its executable once per surface.
        struct Process(Option<u32>, String);
        let (pid, process) = with_states(top.wl_surface(), |states| {
            let meta = states.data_map.get_or_insert(|| {
                let pid = top
                    .wl_surface()
                    .client()
                    .and_then(|client| client.get_credentials(&self.display).ok())
                    .map(|credentials| credentials.pid as u32);
                let process = pid
                    .and_then(|pid| {
                        std::fs::read_link(format!("/proc/{pid}/exe"))
                            .ok()
                            .and_then(|path| {
                                path.file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                            })
                    })
                    .unwrap_or_default();
                Process(pid, process)
            });
            (meta.0, meta.1.clone())
        });
        let limits = self.size_limits(id)?;
        let app_name = app.rsplit('/').next().filter(|part| !part.is_empty());
        let name = if let Some(app_name) = app_name {
            app_name.to_owned()
        } else if !title.is_empty() {
            title.clone()
        } else if !process.is_empty() {
            process.clone()
        } else {
            "Window".into()
        };
        let parent = self.parent(id).map(|(id, modal)| (id.get(), modal));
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
            rect: Default::default(),
            limits,
            minimized: false,
            fill: None,
        })
    }

    pub fn other_viewports(&self) -> impl Iterator<Item = usize> + '_ {
        self.desktop.views.keys().copied().filter(|&id| {
            id != self.viewport
                && self
                    .desktop
                    .output_for(id)
                    .is_none_or(|i| self.desktop.outputs[i].connected)
        })
    }

    pub fn windows(&self) -> impl Iterator<Item = WindowView> {
        self.desktop
            .windows
            .keys()
            .filter_map(|&id| self.window(id))
    }

    pub fn window(&self, id: WindowId) -> Option<WindowView> {
        let root = self.desktop.windows.get(&id)?.wl_surface();
        let geometry = self.desktop.geometry(root);
        Some(WindowView {
            id,
            mapped: geometry.is_some(),
            size: geometry.map(|g| g.size()),
        })
    }

    /// XDG parent relationships can span clients through xdg-foreign.
    pub fn parent(&self, id: WindowId) -> Option<(WindowId, bool)> {
        let root = self.desktop.windows.get(&id)?.wl_surface();
        with_states(root, |states| {
            let role = states
                .data_map
                .get::<XdgToplevelSurfaceData>()?
                .lock()
                .expect("Wayland surface state lock is not poisoned");
            Some((self.desktop.id(role.parent.as_ref()?)?, role.modal))
        })
    }

    /// Committed XDG size hints, in window geometry coordinates.
    pub fn size_limits(&self, id: WindowId) -> Option<axial_management::SizeLimits> {
        let root = self.desktop.windows.get(&id)?.wl_surface();
        Some(with_states(root, |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let attrs = cached.current();
            axial_management::SizeLimits {
                min: [attrs.min_size.w, attrs.min_size.h].map(|n| n.max(1) as u32),
                max: [attrs.max_size.w, attrs.max_size.h]
                    .map(|n| if n == 0 { i32::MAX as u32 } else { n as u32 }),
            }
        }))
    }

    /// A size change is pending through ACK until commit. A focus-only
    /// configure must not stretch a client that chose a smaller geometry.
    pub fn pending_size(&self, id: WindowId) -> Option<[u32; 2]> {
        let root = self.desktop.windows.get(&id)?.wl_surface();
        with_states(root, |states| {
            let xdg = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .expect("Wayland surface has its XDG toplevel state")
                .lock()
                .expect("Wayland surface state lock is not poisoned");
            let size = xdg.current_server_state().size?;
            (Some(size) != xdg.current.size).then_some([size.w as u32, size.h as u32])
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct DrawnSurface {
    pub window: WindowId,
    pub geometry: [u32; 2],
    pub offset: [i64; 2],
    pub order: usize,
}

#[derive(Clone)]
pub struct WindowSnapshot {
    pub size: [u32; 2],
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
    pub blur: Vec<[f32; 4]>,
    pub size: [u32; 2],
    pub uv: [[f32; 2]; 4],
    pub origin: [i32; 2],
}

pub(super) struct Viewport {
    pub stats: Option<Box<crate::stats::Stats>>,
    pub reasons: Damage,
    pub scene: crate::draw::Scene,
    pub layer_seats: HashMap<WlSurface, usize>,
    pub layer_placements: Vec<(LayerSurface, [i32; 2])>,
    pub name: String,
    pub label: TextureRef,
    pub size: [u32; 2],
}

impl Viewport {
    pub(super) fn new(
        renderer: &Renderer,
        name: String,
        size: [u32; 2],
        style: (&str, axial_management::Palette),
    ) -> Result<Self> {
        Ok(Self {
            label: label(renderer, &name, style)?,
            stats: renderer.timing().map(|_| Box::default()),
            reasons: Damage::OUTPUT,
            scene: Default::default(),
            name,
            size,
            layer_seats: HashMap::new(),
            layer_placements: Vec::new(),
        })
    }
    pub fn exclusive_layer(&self, seat: usize) -> Option<WlSurface> {
        use smithay::wayland::shell::wlr_layer::KeyboardInteractivity;
        self.layer_placements
            .iter()
            .rev()
            .find(|(layer, _)| {
                layer.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                    && self
                        .layer_seats
                        .get(layer.wl_surface())
                        .is_none_or(|owner| *owner == seat)
            })
            .map(|(layer, _)| layer.wl_surface().clone())
    }

    pub fn focusable_layer(&self, root: &WlSurface) -> bool {
        self.layer_placements
            .iter()
            .any(|(layer, _)| layer.wl_surface() == root && layer.can_receive_keyboard_focus())
    }
}

pub(super) struct DisplayBinding {
    pub viewport: usize,
    pub connected: bool,
}

pub(super) struct Desktop {
    pub views: BTreeMap<usize, Viewport>,
    next_view: usize,
    pub outputs: Vec<DisplayBinding>,
    pub thumbnail_fps: Option<u8>,
    pub active: usize,
    pub windows: HashMap<WindowId, ToplevelSurface>,
    pub imports: HashMap<WeakDmabuf, ImportedTexture>,
    next_id: u64,
    pub surfaces: HashMap<WlSurface, Surface>,
    // Destroy and detach can precede the WM notification in the same dispatch.
    pub detached: Vec<Surface>,
    pub size: [u32; 2],
    pub pointer: [f64; 2],
    pub cursor: CursorImageStatus,
    pub arrow: TextureRef,
    pub cursors: HashMap<smithay::input::pointer::CursorIcon, Option<cursor::Cursor>>,
    pub dirty: Damage,
    pub changed: std::collections::HashSet<WlSurface>,
}

impl Desktop {
    pub fn new(
        name: String,
        size: [u32; 2],
        renderer: &Renderer,
        style: (&str, axial_management::Palette),
    ) -> Result<Self> {
        Ok(Self {
            next_view: 1,
            views: BTreeMap::from([(0, Viewport::new(renderer, name, size, style)?)]),
            outputs: vec![DisplayBinding {
                viewport: 0,
                connected: true,
            }],
            thumbnail_fps: None,
            active: 0,
            windows: HashMap::new(),
            imports: HashMap::new(),
            next_id: 0,
            surfaces: HashMap::new(),
            detached: Vec::new(),
            size,
            pointer: size.map(|p| f64::from(p) / 2.0),
            cursor: CursorImageStatus::default_named(),
            cursors: HashMap::new(),
            arrow: arrow(renderer)?,
            dirty: Damage::OUTPUT,
            changed: Default::default(),
        })
    }

    pub fn output_for(&self, viewport: usize) -> Option<usize> {
        self.outputs.iter().position(|o| o.viewport == viewport)
    }

    pub fn capture_source(&self, viewport: usize) -> CaptureSource {
        self.output_for(viewport)
            .map_or(CaptureSource::Virtual(viewport), CaptureSource::Physical)
    }

    pub fn active_output(&self) -> usize {
        self.output_for(self.active)
            .expect("active desktop viewport has an output")
    }

    pub fn scene_mut(&mut self, id: usize) -> &mut crate::draw::Scene {
        &mut self.views.get_mut(&id).expect("rendered viewport").scene
    }

    pub fn active_view(&self) -> &Viewport {
        &self.views[&self.active]
    }

    pub fn view(&self, control: &WaylandControl) -> DesktopView<'_> {
        self.view_for(control, self.active)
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

    pub fn view_for(&self, control: &WaylandControl, id: usize) -> DesktopView<'_> {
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
            viewport_focus: Vec::new(),
            display: control.display_handle(),
        }
    }

    pub fn create(&mut self, top: ToplevelSurface) -> Result<WindowId> {
        self.next_id = self.next_id.checked_add(1).ok_or("window IDs exhausted")?;
        let id = WindowId(self.next_id);
        self.windows.insert(id, top);
        Ok(id)
    }

    pub fn id(&self, root: &WlSurface) -> Option<WindowId> {
        self.windows
            .iter()
            .find_map(|(&id, top)| (top.wl_surface() == root).then_some(id))
    }

    pub fn toplevel(&self, id: WindowId) -> Result<&ToplevelSurface> {
        self.windows
            .get(&id)
            .ok_or_else(|| "unknown window in WM action".into())
    }

    pub fn destroy_surface(&mut self, surface: &WlSurface) {
        if matches!(&self.cursor, CursorImageStatus::Surface(cursor) if cursor == surface) {
            self.cursor = CursorImageStatus::default_named();
            self.dirty |= Damage::CURSOR;
        }
        self.detach(surface);
    }

    fn detach(&mut self, surface: &WlSurface) {
        if let Some(content) = self.surfaces.remove(surface) {
            self.dirty |= Damage::SURFACE;
            if content.drawn.get().is_some() {
                self.detached.push(content);
            }
        }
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
                .expect("dmabuf import provides its first plane handle")
                .try_clone_to_owned()?,
            offset: buffer
                .offsets()
                .next()
                .expect("dmabuf import provides its first plane offset"),
            pitch: buffer
                .strides()
                .next()
                .expect("dmabuf import provides its first plane stride"),
        })?;
        self.imports.insert(buffer.weak(), image);
        Ok(())
    }

    pub fn commit(
        &mut self,
        renderer: &Renderer,
        control: &mut WaylandControl,
        commit: SurfaceCommit,
    ) -> Result<Option<Event>> {
        if !commit.surface.is_alive() {
            return Ok(None);
        }
        let surface = commit.surface.clone();
        let was_mapped = self.surfaces.contains_key(&surface);
        self.changed.insert(surface.clone());
        self.dirty |= Damage::SURFACE;
        if let Err(error) = self.apply(renderer, commit) {
            if is_device_lost(error.as_ref()) {
                return Err(error);
            }
            // Rendering a partly applied synchronized subtree would expose an invalid state.
            control.reject(&surface, &error.to_string());
            return Ok(None);
        }
        let mapped = self.surfaces.contains_key(&surface);
        if was_mapped == mapped {
            return Ok(None);
        }
        Ok(self.id(&surface).map(if mapped {
            Event::WindowMapped
        } else {
            Event::WindowUnmapped
        }))
    }

    fn apply(&mut self, renderer: &Renderer, commit: SurfaceCommit) -> Result<()> {
        let SurfaceCommit {
            surface,
            buffer,
            damage,
            opacity,
            blur,
            size,
            uv,
            delta,
        } = commit;
        let Some(size) = size else {
            self.detach(&surface);
            return Ok(());
        };
        let mut current = self.surfaces.get_mut(&surface);
        let mut origin = current.as_deref().map_or([0; 2], |s| s.origin);
        if let Some(offset) = delta {
            for (dst, add) in origin.iter_mut().zip([offset.x, offset.y]) {
                *dst = dst.checked_add(add).ok_or("surface offset overflow")?;
            }
        }
        let previous = current
            .as_deref_mut()
            .zip(damage)
            .filter(|(old, _)| old.size == size && old.uv == uv);
        let texture = match buffer {
            BufferUpdate::Content(shm) => {
                let format = match shm.format {
                    ShmFormat::Argb8888 => TextureFormat::Argb8888Premultiplied,
                    ShmFormat::Xrgb8888 => TextureFormat::Xrgb8888,
                };
                renderer.upload_shm(
                    shm.width,
                    shm.height,
                    format,
                    previous.map(|(old, area)| (&mut old.texture, area)),
                    |area, dest| shm.copy_to(area, dest),
                )?
            }
            BufferUpdate::Dmabuf(content) => {
                let explicit = content.explicit_sync();
                self.imports
                    .get(&content.dmabuf.weak())
                    .ok_or("DMA-BUF import was rejected")?
                    .attach(
                        content,
                        explicit,
                        previous.map(|(old, area)| (&old.texture, area)),
                    )
            }
            BufferUpdate::Unchanged => current.ok_or("missing surface texture")?.texture.clone(),
            BufferUpdate::Detached => unreachable!("detached buffers have no size"),
        };
        let blur = blur.map_or_else(Vec::new, |region| {
            super::draw::normalized_region(&region, size)
        });
        self.surfaces.insert(
            surface,
            Surface {
                drawn: Cell::default(),
                opacity,
                blur,
                texture,
                size,
                uv,
                origin,
            },
        );
        Ok(())
    }
}

fn arrow(renderer: &Renderer) -> Result<TextureRef> {
    const ROWS: [&str; 22] = [
        "#             ",
        "##            ",
        "#.#           ",
        "#..#          ",
        "#...#         ",
        "#....#        ",
        "#.....#       ",
        "#......#      ",
        "#.......#     ",
        "#........#    ",
        "#.........#   ",
        "#..........#  ",
        "#...........# ",
        "#.......######",
        "#...#...#     ",
        "#..###...#    ",
        "#.#  #...#    ",
        "##    #...#   ",
        "#     #...#   ",
        "       #...#  ",
        "       #..#   ",
        "        ##    ",
    ];
    let pixels: Vec<u8> = ROWS
        .iter()
        .flat_map(|r| r.bytes())
        .flat_map(|p| match p {
            b'#' => [20, 15, 12, 255],
            b'.' => [255; 4],
            _ => [0; 4],
        })
        .collect();
    renderer.upload_texture(
        ROWS[0].len() as u32,
        ROWS.len() as u32,
        TextureFormat::Argb8888Premultiplied,
        &pixels,
    )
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
