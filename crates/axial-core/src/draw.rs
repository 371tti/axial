use std::{cell::Cell, collections::HashSet, error::Error};

use axial_renderer::{Content, DrawItem};
use axial_wl::CursorImage;
use smithay::{
    desktop::PopupManager,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Physical, Point, Size, Transform},
    wayland::compositor::{
        RegionAttributes, SubsurfaceCachedState, SurfaceAttributes, SurfaceData, TraversalAction,
        with_states, with_surface_tree_upward,
    },
    wayland::shell::xdg::SurfaceCachedState,
};

use crate::{
    Camera, Effect, Layout, LayoutItem, Rect, SurfaceId, SurfaceIds, SurfaceTextures, WindowId,
};

pub(super) struct WindowSurface {
    pub(super) id: WindowId,
    pub(super) root: WlSurface,
    pub(super) mapped: bool,
}

pub(super) struct DrawList {
    pub items: Vec<DrawItem>,
    pub visible_surfaces: HashSet<SurfaceId>,
    pub hit_items: Vec<HitItem>,
}

pub(super) enum HitItem {
    Surface(HitSurface),
    Block([f32; 4]),
}

pub(super) struct HitSurface {
    pub window: WindowId,
    pub surface: WlSurface,
    pub origin: [f64; 2],
    rect: [f32; 4],
    scale: f64,
    input_region: Option<RegionAttributes>,
}

impl DrawList {
    pub fn hit_test(&self, position: [f64; 2]) -> Option<(WindowId, WlSurface, [f64; 2])> {
        for item in self.hit_items.iter().rev() {
            match item {
                HitItem::Block(rect) if contains(*rect, position) => return None,
                HitItem::Surface(hit) if contains(hit.rect, position) => {
                    let local = [
                        ((position[0] - hit.origin[0]) / hit.scale).floor() as i32,
                        ((position[1] - hit.origin[1]) / hit.scale).floor() as i32,
                    ];
                    if hit
                        .input_region
                        .as_ref()
                        .is_none_or(|region| region.contains((local[0], local[1])))
                    {
                        return Some((hit.window, hit.surface.clone(), hit.origin));
                    }
                }
                _ => {}
            }
        }
        None
    }
}

pub(super) fn build_draw_list(
    layout: &Layout,
    viewport: [u32; 2],
    windows: &[WindowSurface],
    surface_ids: &SurfaceIds,
    surfaces: &SurfaceTextures,
    pointer_position: [f64; 2],
    cursor_image: &CursorImage,
) -> Result<DrawList, Box<dyn Error>> {
    if viewport.contains(&0) {
        return Err("viewport extent must be positive".into());
    }
    validate_camera(layout.camera)?;
    let mut items = Vec::new();
    let mut visible_surfaces = HashSet::new();
    let mut hit_items = Vec::new();

    for item in &layout.items {
        match item {
            LayoutItem::Rectangle(rectangle) => {
                if rectangle
                    .color
                    .iter()
                    .chain(&rectangle.effect.parameters)
                    .any(|value| !value.is_finite())
                {
                    return Err("rectangle color and effect parameters must be finite".into());
                }
                let [x, y, width, height] =
                    screen_rect(rectangle.rect, layout.camera, 1.0, viewport)?;
                if width > 0.0 && height > 0.0 {
                    hit_items.push(HitItem::Block([x, y, width, height]));
                    items.push(DrawItem {
                        rect: [x, y, width, height],
                        uv: [[0.0, 0.0]; 4],
                        content: Content::Solid(rectangle.color),
                        shader: rectangle.effect.shader,
                        parameters: rectangle.effect.parameters,
                    });
                }
            }
            LayoutItem::Window(placement) => {
                if !placement.scale.is_finite() || placement.scale <= 0.0 {
                    return Err("window scale must be finite and positive".into());
                }
                if placement
                    .effect
                    .parameters
                    .iter()
                    .any(|value| !value.is_finite())
                {
                    return Err("window effect parameters must be finite".into());
                }
                let window = windows
                    .iter()
                    .find(|window| window.id == placement.window)
                    .ok_or("layout references an unknown window")?;
                if !window.mapped {
                    continue;
                }

                let geometry = with_states(&window.root, |states| {
                    states
                        .cached_state
                        .get::<SurfaceCachedState>()
                        .current()
                        .geometry
                        .unwrap_or_default()
                });
                let mut trees = vec![(
                    window.root.clone(),
                    [-i64::from(geometry.loc.x), -i64::from(geometry.loc.y)],
                )];
                trees.extend(
                    PopupManager::popups_for_surface(&window.root)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .map(|(popup, location)| {
                            let geometry = popup.geometry();
                            (
                                popup.wl_surface().clone(),
                                [
                                    i64::from(location.x) - i64::from(geometry.loc.x),
                                    i64::from(location.y) - i64::from(geometry.loc.y),
                                ],
                            )
                        }),
                );
                let traversal_error = Cell::new(None);
                for (tree_root, tree_origin) in trees {
                    with_surface_tree_upward(
                        &tree_root,
                        tree_origin,
                        |_, data, parent_origin| {
                            let offset = subsurface_offset(data);
                            match add(*parent_origin, offset) {
                                Some(origin) => TraversalAction::DoChildren(origin),
                                None => {
                                    traversal_error.set(Some("subsurface position overflow"));
                                    TraversalAction::Break
                                }
                            }
                        },
                        |surface, data, tree_origin| {
                            if traversal_error.get().is_some() {
                                return;
                            }
                            let Some(surface_id) = surface_ids.get(surface) else {
                                return;
                            };
                            let Some(content) = surfaces.content(surface_id) else {
                                return;
                            };
                            if content.scale <= 0 {
                                traversal_error.set(Some("buffer scale must be positive"));
                                return;
                            }
                            let Some(surface_origin) = add(*tree_origin, subsurface_offset(data))
                                .and_then(|origin| add(placement.origin, origin))
                                .and_then(|origin| add(origin, content.origin))
                            else {
                                traversal_error.set(Some("surface position overflow"));
                                return;
                            };
                            let transform: Transform = content.transform.into();
                            let size =
                                transform
                                    .invert()
                                    .transform_size(Size::<f64, Physical>::from((
                                        f64::from(content.width),
                                        f64::from(content.height),
                                    )));
                            let logical_size = [
                                size.w / f64::from(content.scale),
                                size.h / f64::from(content.scale),
                            ];
                            let rect = match screen_box(
                                surface_origin,
                                logical_size,
                                layout.camera,
                                placement.scale,
                                viewport,
                            ) {
                                Ok(rect) => rect,
                                Err(_) => {
                                    traversal_error.set(Some("invalid surface geometry"));
                                    return;
                                }
                            };
                            let [x, y, width, height] = rect;
                            if width > 0.0 && height > 0.0 {
                                visible_surfaces.insert(surface_id);
                                let input_region = with_states(surface, |states| {
                                    let mut attributes =
                                        states.cached_state.get::<SurfaceAttributes>();
                                    attributes.current().input_region.clone()
                                });
                                let scale = layout.camera.scale * placement.scale;
                                hit_items.push(HitItem::Surface(HitSurface {
                                    window: placement.window,
                                    surface: surface.clone(),
                                    origin: [
                                        f64::from(x) - content.origin[0] as f64 * scale,
                                        f64::from(y) - content.origin[1] as f64 * scale,
                                    ],
                                    rect: [x, y, width, height],
                                    scale,
                                    input_region,
                                }));
                                items.push(DrawItem {
                                    rect: [x, y, width, height],
                                    uv: surface_uv(transform, content.width, content.height, size),
                                    content: Content::Texture(content.texture.clone()),
                                    shader: placement.effect.shader,
                                    parameters: placement.effect.parameters,
                                });
                            }
                        },
                        |_, _, _| true,
                    );
                }
                if let Some(error) = traversal_error.get() {
                    return Err(error.into());
                }
            }
        }
    }
    append_cursor(
        pointer_position,
        cursor_image,
        viewport,
        surface_ids,
        surfaces,
        &mut items,
        &mut visible_surfaces,
    )?;
    Ok(DrawList {
        items,
        visible_surfaces,
        hit_items,
    })
}

fn append_cursor(
    position: [f64; 2],
    image: &CursorImage,
    viewport: [u32; 2],
    surface_ids: &SurfaceIds,
    surfaces: &SurfaceTextures,
    items: &mut Vec<DrawItem>,
    visible_surfaces: &mut HashSet<SurfaceId>,
) -> Result<(), Box<dyn Error>> {
    const OUTPUT_CAMERA: Camera = Camera {
        origin: [0, 0],
        fractional_offset: [0.0, 0.0],
        scale: 1.0,
    };
    match image {
        CursorImage::Hidden => return Ok(()),
        CursorImage::Default => {
            let [x, y, width, height] = screen_box(
                [position[0].floor() as i64, position[1].floor() as i64],
                [9.0, 15.0],
                OUTPUT_CAMERA,
                1.0,
                viewport,
            )?;
            if width > 0.0 && height > 0.0 {
                items.push(DrawItem {
                    rect: [x, y, width, height],
                    uv: [[0.0, 0.0]; 4],
                    content: Content::Solid([1.0; 4]),
                    shader: Effect::default().shader,
                    parameters: [0.0; 4],
                });
            }
            return Ok(());
        }
        CursorImage::Surface(surface, hotspot) => {
            let Some(surface_id) = surface_ids.get(surface) else {
                return Ok(());
            };
            let Some(content) = surfaces.content(surface_id) else {
                return Ok(());
            };
            if content.scale <= 0 {
                return Err("cursor buffer scale must be positive".into());
            }
            let origin = [
                (position[0].floor() as i64)
                    .checked_sub(i64::from(hotspot[0]))
                    .and_then(|x| x.checked_add(content.origin[0]))
                    .ok_or("cursor x position overflow")?,
                (position[1].floor() as i64)
                    .checked_sub(i64::from(hotspot[1]))
                    .and_then(|y| y.checked_add(content.origin[1]))
                    .ok_or("cursor y position overflow")?,
            ];
            let transform: Transform = content.transform.into();
            let size = transform
                .invert()
                .transform_size(Size::<f64, Physical>::from((
                    f64::from(content.width),
                    f64::from(content.height),
                )));
            let logical_size = [
                size.w / f64::from(content.scale),
                size.h / f64::from(content.scale),
            ];
            let [x, y, width, height] =
                screen_box(origin, logical_size, OUTPUT_CAMERA, 1.0, viewport)?;
            if width > 0.0 && height > 0.0 {
                visible_surfaces.insert(surface_id);
                items.push(DrawItem {
                    rect: [x, y, width, height],
                    uv: surface_uv(transform, content.width, content.height, size),
                    content: Content::Texture(content.texture.clone()),
                    shader: Effect::default().shader,
                    parameters: [0.0; 4],
                });
            }
            return Ok(());
        }
    }
}

fn contains(rect: [f32; 4], position: [f64; 2]) -> bool {
    position[0] >= f64::from(rect[0])
        && position[1] >= f64::from(rect[1])
        && position[0] < f64::from(rect[0] + rect[2])
        && position[1] < f64::from(rect[1] + rect[3])
}

fn subsurface_offset(data: &SurfaceData) -> [i64; 2] {
    if data.role != Some("subsurface") {
        return [0, 0];
    }
    let mut state = data.cached_state.get::<SubsurfaceCachedState>();
    let location = state.current().location;
    [i64::from(location.x), i64::from(location.y)]
}

fn add(a: [i64; 2], b: [i64; 2]) -> Option<[i64; 2]> {
    Some([a[0].checked_add(b[0])?, a[1].checked_add(b[1])?])
}

fn validate_camera(camera: Camera) -> Result<(), Box<dyn Error>> {
    if !camera.scale.is_finite()
        || camera.scale <= 0.0
        || camera
            .fractional_offset
            .iter()
            .any(|value| !value.is_finite())
    {
        return Err("camera values must be finite and scale must be positive".into());
    }
    Ok(())
}

fn screen_rect(
    rect: Rect,
    camera: Camera,
    item_scale: f64,
    viewport: [u32; 2],
) -> Result<[f32; 4], Box<dyn Error>> {
    let width = rect
        .x1
        .checked_sub(rect.x0)
        .filter(|width| *width > 0)
        .ok_or("rectangle width is invalid")?;
    let height = rect
        .y1
        .checked_sub(rect.y0)
        .filter(|height| *height > 0)
        .ok_or("rectangle height is invalid")?;
    screen_box(
        [rect.x0, rect.y0],
        [width as f64, height as f64],
        camera,
        item_scale,
        viewport,
    )
}

fn screen_box(
    origin: [i64; 2],
    size: [f64; 2],
    camera: Camera,
    item_scale: f64,
    viewport: [u32; 2],
) -> Result<[f32; 4], Box<dyn Error>> {
    if !item_scale.is_finite()
        || item_scale <= 0.0
        || size.iter().any(|n| !n.is_finite() || *n <= 0.0)
    {
        return Err("draw rectangle must have finite positive size and scale".into());
    }
    let world_x = origin[0]
        .checked_sub(camera.origin[0])
        .ok_or("camera x offset overflow")?;
    let world_y = origin[1]
        .checked_sub(camera.origin[1])
        .ok_or("camera y offset overflow")?;
    let scale = camera.scale * item_scale;
    let x = (world_x as f64 - camera.fractional_offset[0]) * scale;
    let y = (world_y as f64 - camera.fractional_offset[1]) * scale;
    let width = size[0] * scale;
    let height = size[1] * scale;
    let right = x + width;
    let bottom = y + height;
    if [x, y, width, height, right, bottom]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err("draw rectangle exceeds floating-point range".into());
    }
    if right <= 0.0 || bottom <= 0.0 || x >= f64::from(viewport[0]) || y >= f64::from(viewport[1]) {
        return Ok([0.0; 4]);
    }
    const MAX_RENDER_COORD: f64 = 8_388_608.0;
    if [x, y, width, height]
        .iter()
        .any(|value| value.abs() > MAX_RENDER_COORD)
    {
        return Err("visible rectangle exceeds supported coordinate precision".into());
    }
    Ok([x as f32, y as f32, width as f32, height as f32])
}

fn surface_uv(
    transform: Transform,
    width: u32,
    height: u32,
    transformed_size: Size<f64, Physical>,
) -> [[f32; 2]; 4] {
    let points = [
        (0.0, 0.0),
        (transformed_size.w, 0.0),
        (transformed_size.w, transformed_size.h),
        (0.0, transformed_size.h),
    ];
    points.map(|(x, y)| {
        let point =
            transform.transform_point_in(Point::<f64, Physical>::from((x, y)), &transformed_size);
        [
            (point.x / f64::from(width)) as f32,
            (point.y / f64::from(height)) as f32,
        ]
    })
}
