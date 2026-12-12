use std::{collections::HashMap, error::Error};

pub use axial_renderer::{PULSE_SHADER, RenderTargetId, RenderTargetInfo, ShaderId, ShaderSource};
use axial_renderer::{Renderer, TextureFormat, TextureRef};
use axial_wl::{BufferUpdate, CursorImage, FrameCallbacks, ShmFormat, SurfaceCommit};
use smithay::{
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::{Logical, Point},
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
};

mod draw;
mod runtime;

pub use runtime::run;

use draw::{WindowSurface, build_draw_list};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowId(u64);

impl WindowId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WindowView {
    pub id: WindowId,
    pub mapped: bool,
    pub size: Option<[u32; 2]>,
}

pub struct DesktopView {
    windows: Vec<WindowView>,
    pub output_size: [u32; 2],
}

impl DesktopView {
    pub fn windows(&self) -> &[WindowView] {
        &self.windows
    }

    pub fn window(&self, id: WindowId) -> Option<&WindowView> {
        self.windows.iter().find(|window| window.id == id)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    WindowCreated(WindowId),
    WindowMapped(WindowId),
    WindowUnmapped(WindowId),
    WindowDestroyed(WindowId),
    ConfigureAck(WindowId),
    WindowMinimizeRequested(WindowId),
    WindowStateRequested {
        window: WindowId,
        maximized: Option<bool>,
        fullscreen: Option<bool>,
    },
    WindowMoveRequest {
        window: WindowId,
        button: u32,
        pointer: [f64; 2],
    },
    WindowResizeRequest {
        window: WindowId,
        button: u32,
        pointer: [f64; 2],
        edges: [i8; 2],
    },
    PointerMotion {
        position: [f64; 2],
        window: Option<WindowId>,
        grabbed: bool,
    },
    PointerButton {
        button: u32,
        pressed: bool,
        window: Option<WindowId>,
        grabbed: bool,
    },
    PointerAxis {
        horizontal: f64,
        vertical: f64,
        window: Option<WindowId>,
        grabbed: bool,
    },
    KeyboardKey {
        key: u32,
        pressed: bool,
    },
}

pub struct WmResponse {
    pub actions: Vec<Action>,
    pub input: InputDisposition,
}

pub enum Action {
    Focus(Option<WindowId>),
    Configure(WindowId, ConfigureRequest),
    Close(WindowId),
    Redraw,
}

pub struct ConfigureRequest {
    pub size: Option<[u32; 2]>,
    pub maximized: Option<bool>,
    pub fullscreen: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputDisposition {
    Forward,
    Consume,
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub origin: [i64; 2],
    pub fractional_offset: [f64; 2],
    pub scale: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Effect {
    pub shader: ShaderId,
    pub parameters: [f32; 4],
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            shader: ShaderId::DEFAULT,
            parameters: [0.0; 4],
        }
    }
}

pub struct Layout {
    pub camera: Camera,
    pub items: Vec<LayoutItem>,
    pub next_frame: bool,
}

pub enum LayoutItem {
    Window(WindowPlacement),
    Rectangle(RectanglePlacement),
}

pub struct WindowPlacement {
    pub window: WindowId,
    pub origin: [i64; 2],
    pub scale: f64,
    pub effect: Effect,
}

pub struct RectanglePlacement {
    pub rect: Rect,
    pub color: [f32; 4],
    pub effect: Effect,
}

pub trait WindowManager {
    fn update(&mut self, desktop: &DesktopView, event: Event) -> WmResponse;

    fn layout(&self, desktop: &DesktopView, now: std::time::Instant) -> Layout;

    fn shaders(&self) -> &[ShaderSource] {
        &[]
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct SurfaceId(u64);

#[derive(Default)]
struct SurfaceIds {
    next: u64,
    ids: HashMap<WlSurface, SurfaceId>,
}

impl SurfaceIds {
    fn get_or_insert(&mut self, surface: &WlSurface) -> Result<SurfaceId, Box<dyn Error>> {
        if let Some(id) = self.ids.get(surface) {
            return Ok(*id);
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or("surface id space exhausted")?;
        let id = SurfaceId(self.next);
        self.ids.insert(surface.clone(), id);
        Ok(id)
    }

    fn remove(&mut self, surface: &WlSurface) -> Option<SurfaceId> {
        self.ids.remove(surface)
    }

    fn get(&self, surface: &WlSurface) -> Option<SurfaceId> {
        self.ids.get(surface).copied()
    }
}

struct SurfaceTexture {
    pub(crate) texture: TextureRef,
    pub(crate) width: u32,
    pub(crate) height: u32,
    bytes: usize,
    pub(crate) scale: i32,
    pub(crate) transform: smithay::reexports::wayland_server::protocol::wl_output::Transform,
    pub(crate) origin: [i64; 2],
}

const MAX_TEXTURE_BYTES: usize = 256 * 1024 * 1024;
const MAX_FRAME_CALLBACKS: usize = 16_384;

#[derive(Default)]
struct SurfaceTextures {
    current: HashMap<SurfaceId, SurfaceTexture>,
    retired: Vec<(TextureRef, usize)>,
    bytes: usize,
}

impl SurfaceTextures {
    fn apply_commit(
        &mut self,
        renderer: &Renderer,
        surface: SurfaceId,
        commit: &mut SurfaceCommit,
        retain_old: bool,
    ) -> Result<FrameCallbacks, Box<dyn Error>> {
        match &commit.buffer {
            BufferUpdate::Unchanged => {
                if let Some(current) = self.current.get_mut(&surface) {
                    let mut origin = current.origin;
                    apply_delta(&mut origin, commit.delta)?;
                    current.scale = commit.scale;
                    current.transform = commit.transform;
                    current.origin = origin;
                }
            }
            BufferUpdate::Detached => {
                self.remove(surface, retain_old);
            }
            BufferUpdate::Content(content) => {
                if commit.scale <= 0 {
                    return Err("buffer scale must be positive".into());
                }
                let bytes = content.pixels.len();
                let old_bytes = self
                    .current
                    .get(&surface)
                    .map_or(0, |current| current.bytes);
                let total = self
                    .bytes
                    .checked_sub(if retain_old { 0 } else { old_bytes })
                    .and_then(|total| total.checked_add(bytes))
                    .ok_or("texture memory accounting overflow")?;
                if total > MAX_TEXTURE_BYTES {
                    commit.surface.post_error(
                        smithay::reexports::wayland_server::protocol::wl_surface::Error::InvalidSize,
                        "total surface texture memory limit exceeded",
                    );
                    return Ok(FrameCallbacks::default());
                }
                let mut origin = self
                    .current
                    .get(&surface)
                    .map(|current| current.origin)
                    .unwrap_or([0, 0]);
                apply_delta(&mut origin, commit.delta)?;
                let format = match content.format {
                    ShmFormat::Argb8888 => TextureFormat::Argb8888Premultiplied,
                    ShmFormat::Xrgb8888 => TextureFormat::Xrgb8888,
                };
                let texture = renderer.upload_texture(
                    content.width,
                    content.height,
                    format,
                    &content.pixels,
                )?;
                if let Some(old) = self.current.remove(&surface) {
                    if retain_old {
                        self.retired.push((old.texture, old.bytes));
                    }
                }
                self.bytes = total;
                self.current.insert(
                    surface,
                    SurfaceTexture {
                        texture,
                        width: content.width,
                        height: content.height,
                        bytes,
                        scale: commit.scale,
                        transform: commit.transform,
                        origin,
                    },
                );
            }
        }
        Ok(std::mem::take(&mut commit.callbacks))
    }

    fn content(&self, surface: SurfaceId) -> Option<&SurfaceTexture> {
        self.current.get(&surface)
    }

    fn remove(&mut self, surface: SurfaceId, retain_old: bool) {
        if let Some(old) = self.current.remove(&surface) {
            if retain_old {
                self.retired.push((old.texture, old.bytes));
            } else {
                self.bytes -= old.bytes;
            }
        }
    }

    fn release_retired(&mut self) {
        self.bytes -= self.retired.iter().map(|(_, bytes)| bytes).sum::<usize>();
        self.retired.clear();
    }
}

fn apply_delta(
    origin: &mut [i64; 2],
    delta: Option<Point<i32, Logical>>,
) -> Result<(), Box<dyn Error>> {
    if let Some(delta) = delta {
        origin[0] = origin[0]
            .checked_add(i64::from(delta.x))
            .ok_or("surface offset overflow")?;
        origin[1] = origin[1]
            .checked_add(i64::from(delta.y))
            .ok_or("surface offset overflow")?;
    }
    Ok(())
}

pub struct Core {
    renderer: Renderer,
    started: std::time::Instant,
    output_size: [u32; 2],
    surfaces: SurfaceTextures,
    surface_ids: SurfaceIds,
    windows: Vec<WindowSurface>,
    surface_callbacks: HashMap<SurfaceId, FrameCallbacks>,
    submitted_callbacks: HashMap<RenderTargetId, HashMap<SurfaceId, FrameCallbacks>>,
    frame_callback_count: usize,
    next_window_id: u64,
    pointer_position: [f64; 2],
    cursor_image: CursorImage,
    in_flight: bool,
    dirty: bool,
}

impl Core {
    pub fn new(output_size: [u32; 2]) -> Result<Self, Box<dyn Error>> {
        Self::with_renderer(output_size, Renderer::new(output_size[0], output_size[1])?)
    }

    pub fn new_for_drm(
        output_size: [u32; 2],
        drm_major: i64,
        drm_minor: i64,
    ) -> Result<Self, Box<dyn Error>> {
        Self::with_renderer(
            output_size,
            Renderer::new_for_drm(output_size[0], output_size[1], drm_major, drm_minor)?,
        )
    }

    fn with_renderer(output_size: [u32; 2], renderer: Renderer) -> Result<Self, Box<dyn Error>> {
        if output_size.contains(&0) {
            return Err("output extent must be nonzero".into());
        }
        Ok(Self {
            renderer,
            started: std::time::Instant::now(),
            output_size,
            surfaces: SurfaceTextures::default(),
            surface_ids: SurfaceIds::default(),
            windows: Vec::new(),
            surface_callbacks: HashMap::new(),
            submitted_callbacks: HashMap::new(),
            frame_callback_count: 0,
            next_window_id: 0,
            pointer_position: [0.0; 2],
            cursor_image: CursorImage::Default,
            in_flight: false,
            dirty: true,
        })
    }

    pub fn output_size(&self) -> [u32; 2] {
        self.output_size
    }

    pub(crate) fn hit_test(
        &self,
        wm: &impl WindowManager,
        now: std::time::Instant,
        position: [f64; 2],
    ) -> Result<Option<(WindowId, WlSurface, [f64; 2])>, Box<dyn Error>> {
        if position.iter().any(|value| !value.is_finite()) {
            return Err("pointer position must be finite".into());
        }
        let layout = wm.layout(&self.desktop_view(), now);
        let draw_list = build_draw_list(
            &layout,
            self.output_size,
            &self.windows,
            &self.surface_ids,
            &self.surfaces,
            self.pointer_position,
            &self.cursor_image,
        )?;
        Ok(draw_list.hit_test(position))
    }

    pub fn export_target(&self, id: RenderTargetId) -> Result<RenderTargetInfo, Box<dyn Error>> {
        Ok(self.renderer.export_target(id)?)
    }

    pub fn register_shader(&mut self, shader: ShaderSource) -> Result<ShaderId, Box<dyn Error>> {
        Ok(self.renderer.register_shader(shader)?)
    }

    pub fn desktop_view(&self) -> DesktopView {
        DesktopView {
            windows: self
                .windows
                .iter()
                .map(|window| WindowView {
                    id: window.id,
                    mapped: window.mapped,
                    size: with_states(&window.root, |states| {
                        states
                            .cached_state
                            .get::<SurfaceCachedState>()
                            .current()
                            .geometry
                            .map(|geometry| {
                                [geometry.size.w.max(1) as u32, geometry.size.h.max(1) as u32]
                            })
                    })
                    .or_else(|| {
                        self.surface_ids
                            .get(&window.root)
                            .and_then(|id| self.surfaces.content(id))
                            .map(|content| {
                                use smithay::utils::{Buffer, Size, Transform};
                                let transform: Transform = content.transform.into();
                                let size =
                                    Size::<u32, Buffer>::from((content.width, content.height))
                                        .to_logical(content.scale as u32, transform);
                                [size.w.max(1), size.h.max(1)]
                            })
                    }),
                })
                .collect(),
            output_size: self.output_size,
        }
    }

    pub fn update_wm(&mut self, wm: &mut impl WindowManager, event: Event) -> WmResponse {
        let response = wm.update(&self.desktop_view(), event);
        if response
            .actions
            .iter()
            .any(|action| matches!(action, Action::Redraw))
        {
            self.dirty = true;
        }
        response
    }

    pub fn create_window(&mut self, root: WlSurface) -> Result<WindowId, Box<dyn Error>> {
        self.next_window_id = self
            .next_window_id
            .checked_add(1)
            .ok_or("window id space exhausted")?;
        let id = WindowId(self.next_window_id);
        self.windows.push(WindowSurface {
            id,
            root,
            mapped: false,
        });
        Ok(id)
    }

    pub fn destroy_window(&mut self, id: WindowId) {
        self.windows.retain(|window| window.id != id);
        self.dirty = true;
    }

    pub fn surface_commit(&mut self, mut commit: SurfaceCommit) -> Result<(), Box<dyn Error>> {
        if self
            .frame_callback_count
            .checked_add(commit.callbacks.len())
            .is_none_or(|count| count > MAX_FRAME_CALLBACKS)
        {
            commit.surface.post_error(
                smithay::reexports::wayland_server::protocol::wl_surface::Error::InvalidSize,
                "too many outstanding frame callbacks",
            );
            return Ok(());
        }
        let surface_id = self.surface_ids.get_or_insert(&commit.surface)?;
        let root = self
            .windows
            .iter()
            .position(|window| window.root == commit.surface);
        let detached = matches!(commit.buffer, BufferUpdate::Detached);
        let changed_content = matches!(commit.buffer, BufferUpdate::Content(_));
        let callbacks =
            self.surfaces
                .apply_commit(&self.renderer, surface_id, &mut commit, self.in_flight)?;
        self.frame_callback_count += callbacks.len();
        self.surface_callbacks
            .entry(surface_id)
            .or_default()
            .append(callbacks);
        if let Some(index) = root {
            if detached {
                self.windows[index].mapped = false;
            } else if changed_content {
                self.windows[index].mapped = true;
            }
        }
        self.dirty = true;
        Ok(())
    }

    pub fn surface_destroyed(&mut self, surface: &WlSurface) {
        if matches!(&self.cursor_image, CursorImage::Surface(cursor, _) if cursor == surface) {
            self.cursor_image = CursorImage::Default;
            self.dirty = true;
        }
        if let Some(id) = self.surface_ids.remove(surface) {
            self.surfaces.remove(id, self.in_flight);
            if let Some(callbacks) = self.surface_callbacks.remove(&id) {
                self.frame_callback_count -= callbacks.len();
            }
            for callbacks in self.submitted_callbacks.values_mut() {
                if let Some(callbacks) = callbacks.remove(&id) {
                    self.frame_callback_count -= callbacks.len();
                }
            }
            self.dirty = true;
        }
    }

    pub fn needs_redraw(&self) -> bool {
        self.dirty
    }

    pub(crate) fn invalidate(&mut self) {
        self.dirty = true;
    }

    pub(crate) fn set_pointer_position(&mut self, position: [f64; 2]) {
        let moved = self.pointer_position != position;
        self.pointer_position = position;
        if moved && !matches!(&self.cursor_image, CursorImage::Hidden) {
            self.dirty = true;
        }
    }

    pub(crate) fn set_cursor_image(&mut self, image: CursorImage) {
        self.cursor_image = image;
        self.dirty = true;
    }

    pub fn render(
        &mut self,
        target: RenderTargetId,
        layout: &Layout,
        time: f32,
    ) -> Result<(), Box<dyn Error>> {
        if self.in_flight {
            return Err("renderer has an unfinished submission".into());
        }
        let draw_list = build_draw_list(
            layout,
            self.output_size,
            &self.windows,
            &self.surface_ids,
            &self.surfaces,
            self.pointer_position,
            &self.cursor_image,
        )?;
        if self.submitted_callbacks.contains_key(&target) {
            return Err("render target still owns unpresented callbacks".into());
        }
        self.renderer.render(target, &draw_list.items, time)?;
        let callbacks = draw_list
            .visible_surfaces
            .into_iter()
            .filter_map(|surface| {
                self.surface_callbacks
                    .remove(&surface)
                    .map(|callbacks| (surface, callbacks))
            })
            .collect();
        self.submitted_callbacks.insert(target, callbacks);
        self.in_flight = true;
        self.dirty = layout.next_frame;
        Ok(())
    }

    pub fn render_if_dirty(
        &mut self,
        wm: &impl WindowManager,
        now: std::time::Instant,
        target: RenderTargetId,
    ) -> Result<Option<RenderTargetId>, Box<dyn Error>> {
        if !self.dirty || self.in_flight {
            return Ok(None);
        }
        let layout = wm.layout(&self.desktop_view(), now);
        let time = now.saturating_duration_since(self.started).as_secs_f32();
        self.render(target, &layout, time)?;
        Ok(Some(target))
    }

    pub fn poll_gpu(&mut self) -> Result<Option<RenderTargetId>, Box<dyn Error>> {
        if !self.in_flight {
            return Ok(None);
        }
        let target = self.renderer.poll_completion()?;
        if target.is_some() {
            self.in_flight = false;
            self.surfaces.release_retired();
        }
        Ok(target)
    }

    pub fn presentation_complete(&mut self, target: RenderTargetId) -> FrameCallbacks {
        let mut callbacks = FrameCallbacks::default();
        if let Some(submitted) = self.submitted_callbacks.remove(&target) {
            for (_, surface_callbacks) in submitted {
                callbacks.append(surface_callbacks);
            }
        }
        self.frame_callback_count -= callbacks.len();
        callbacks
    }

    pub fn presentation_failed(&mut self, target: RenderTargetId) {
        if let Some(submitted) = self.submitted_callbacks.remove(&target) {
            for (surface, callbacks) in submitted {
                self.surface_callbacks
                    .entry(surface)
                    .or_default()
                    .append(callbacks);
            }
        }
        self.dirty = true;
    }
}
