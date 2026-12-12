use std::collections::HashMap;

use axial_renderer::{Renderer, TextureFormat, TextureRef, is_device_lost};
use axial_wl::{BufferUpdate, CursorImage, ShmFormat, SurfaceCommit, WaylandControl};
use smithay::{
    reexports::wayland_server::{
        Resource,
        protocol::wl_surface::{self, WlSurface},
    },
    utils::{Buffer, Size, Transform},
    wayland::shell::xdg::ToplevelSurface,
};

use crate::{Event, Result, WindowId, WindowView};

pub struct DesktopView<'a> {
    desktop: &'a Desktop,
    pub output_size: [u32; 2],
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
            size: geometry.map(|g| [(g.x1 - g.x0) as u32, (g.y1 - g.y0) as u32]),
        })
    }
}

/// No texture retirement list. An outstanding Vulkan submission owns exactly the
/// references it recorded, even if the client replaces or destroys a surface.
pub(super) struct Surface {
    pub texture: TextureRef,
    pixels: [u32; 2],
    pub size: [u32; 2],
    pub transform: Transform,
    pub origin: [i64; 2],
}

pub(super) struct Desktop {
    pub windows: HashMap<WindowId, ToplevelSurface>,
    next_id: u64,
    pub surfaces: HashMap<WlSurface, Surface>,
    pub size: [u32; 2],
    pub pointer: [f64; 2],
    pub cursor: CursorImage,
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
            cursor: CursorImage::Default,
            arrow: arrow(renderer)?,
            dirty: true,
        })
    }

    pub fn view(&self) -> DesktopView<'_> {
        DesktopView {
            desktop: self,
            output_size: self.size,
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
        if matches!(&self.cursor, CursorImage::Surface(cursor, _) if cursor == surface) {
            self.cursor = CursorImage::Default;
            self.dirty = true;
        }
        self.dirty |= self.surfaces.remove(surface).is_some();
    }

    pub fn commit(&mut self, renderer: &Renderer, commit: SurfaceCommit) -> Result<Option<Event>> {
        let surface = commit.surface.clone();
        let was_mapped = self.surfaces.contains_key(&surface);
        self.dirty |= commit.changed;
        if let Err(error) = self.apply(renderer, commit) {
            if is_device_lost(error.as_ref()) {
                return Err(error);
            }
            // Rendering a partly applied synchronized subtree would expose an invalid state.
            WaylandControl::reject(&surface, &error.to_string());
            self.surfaces
                .retain(|s, _| !s.id().same_client_as(&surface.id()));
            self.dirty = true;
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
            scale,
            transform,
            delta,
            ..
        } = commit;
        let current = self.surfaces.get(&surface);
        let pixels = match &buffer {
            BufferUpdate::Detached => {
                self.surfaces.remove(&surface);
                return Ok(());
            }
            BufferUpdate::Unchanged => match current {
                Some(content) => content.pixels,
                None => return Ok(()),
            },
            BufferUpdate::Content(shm) => [shm.width, shm.height],
        };
        if scale <= 0 || pixels.iter().any(|p| p % scale as u32 != 0) {
            surface.post_error(
                wl_surface::Error::InvalidSize,
                "buffer dimensions must be a multiple of the surface scale",
            );
            return Err("invalid logical surface size".into());
        }
        let transform = Transform::from(transform);
        let logical =
            Size::<u32, Buffer>::from((pixels[0], pixels[1])).to_logical(scale as u32, transform);
        let mut origin = current.map_or([0; 2], |content| content.origin);
        if let Some(offset) = delta {
            for (dst, add) in origin.iter_mut().zip([offset.x, offset.y]) {
                *dst = dst
                    .checked_add(i64::from(add))
                    .ok_or("surface offset overflow")?;
            }
        }
        let texture = match buffer {
            BufferUpdate::Content(shm) => {
                let format = match shm.format {
                    ShmFormat::Argb8888 => TextureFormat::Argb8888Premultiplied,
                    ShmFormat::Xrgb8888 => TextureFormat::Xrgb8888,
                };
                renderer.upload_shm(shm.width, shm.height, format, |dest| shm.copy_to(dest))?
            }
            _ => current.unwrap().texture.clone(),
        };
        self.surfaces.insert(
            surface,
            Surface {
                texture,
                pixels,
                size: [logical.w, logical.h],
                transform,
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
