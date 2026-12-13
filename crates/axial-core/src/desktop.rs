use std::collections::HashMap;

use axial_renderer::{Renderer, TextureFormat, TextureRef, is_device_lost};
use axial_wl::{BufferUpdate, ShmFormat, SurfaceCommit, WaylandControl};
use smithay::{
    input::pointer::CursorImageStatus,
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::Transform,
    wayland::{
        compositor::with_states,
        shell::xdg::{SurfaceCachedState, ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use crate::{Event, Result, WindowId, WindowView};

pub struct DesktopView<'a> {
    desktop: &'a Desktop,
    pub output_size: [u32; 2],
    pub pointer_position: [f64; 2],
    pub focused_window: Option<WindowId>,
}

impl DesktopView<'_> {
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
            // Subsurface bounds can span more than the xdg_toplevel size range.
            size: geometry
                .map(|g| [g.x1 - g.x0, g.y1 - g.y0].map(|n| n.min(i64::from(i32::MAX)) as u32)),
        })
    }

    /// Committed XDG size hints, in window geometry coordinates.
    pub fn size_limits(&self, id: WindowId) -> Option<[[u32; 2]; 2]> {
        let root = self.desktop.windows.get(&id)?.wl_surface();
        Some(with_states(root, |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let attrs = cached.current();
            [
                (attrs.min_size.w, attrs.max_size.w),
                (attrs.min_size.h, attrs.max_size.h),
            ]
            .map(|(min, max)| {
                let max = if max == 0 { i32::MAX } else { max };
                [min.max(1) as u32, max as u32]
            })
        }))
    }

    /// Latest configured size while the client still needs to acknowledge or commit it.
    pub fn pending_size(&self, id: WindowId) -> Option<[u32; 2]> {
        let root = self.desktop.windows.get(&id)?.wl_surface();
        with_states(root, |states| {
            let xdg = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .unwrap()
                .lock()
                .unwrap();
            if !xdg.pending_configures().is_empty() || xdg.configure_serial != xdg.current_serial {
                xdg.current_server_state()
                    .size
                    .map(|size| [size.w as u32, size.h as u32])
            } else {
                None
            }
        })
    }
}

/// No texture retirement list. An outstanding Vulkan submission owns exactly the
/// references it recorded, even if the client replaces or destroys a surface.
pub(super) struct Surface {
    pub texture: TextureRef,
    pub size: [u32; 2],
    pub transform: Transform,
    pub origin: [i32; 2],
}

pub(super) struct Desktop {
    pub windows: HashMap<WindowId, ToplevelSurface>,
    next_id: u64,
    pub surfaces: HashMap<WlSurface, Surface>,
    pub size: [u32; 2],
    pub pointer: [f64; 2],
    pub cursor: CursorImageStatus,
    pub arrow: TextureRef,
    pub dirty: bool,
}

impl Desktop {
    pub fn new(size: [u32; 2], renderer: &Renderer) -> Result<Self> {
        Ok(Self {
            windows: HashMap::new(),
            next_id: 0,
            surfaces: HashMap::new(),
            size,
            pointer: size.map(|p| f64::from(p) / 2.0),
            cursor: CursorImageStatus::default_named(),
            arrow: arrow(renderer)?,
            dirty: true,
        })
    }

    pub fn view(&self, control: &WaylandControl) -> DesktopView<'_> {
        let focused_window = control
            .keyboard_focus()
            .as_ref()
            .and_then(|surface| self.id(surface));
        DesktopView {
            desktop: self,
            output_size: self.size,
            pointer_position: self.pointer,
            focused_window,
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
            self.dirty = true;
        }
        self.dirty |= self.surfaces.remove(surface).is_some();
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
        self.dirty = true;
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
            size,
            transform,
            delta,
        } = commit;
        let Some(size) = size else {
            self.surfaces.remove(&surface);
            return Ok(());
        };
        let current = self.surfaces.get_mut(&surface);
        let mut origin = current.as_deref().map_or([0; 2], |s| s.origin);
        if let Some(offset) = delta {
            for (dst, add) in origin.iter_mut().zip([offset.x, offset.y]) {
                *dst = dst.checked_add(add).ok_or("surface offset overflow")?;
            }
        }
        if let BufferUpdate::Content(shm) = buffer {
            let format = match shm.format {
                ShmFormat::Argb8888 => TextureFormat::Argb8888Premultiplied,
                ShmFormat::Xrgb8888 => TextureFormat::Xrgb8888,
            };
            let texture =
                renderer.upload_shm(shm.width, shm.height, format, |dest| shm.copy_to(dest))?;
            self.surfaces.insert(
                surface,
                Surface {
                    texture,
                    size,
                    transform,
                    origin,
                },
            );
        } else if let Some(current) = current {
            current.size = size;
            current.transform = transform;
            current.origin = origin;
        }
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
