use super::{Renderer, Result, TextureFormat, TextureRef};
use axial_renderer::{Content, DrawItem, RoundedClip};
use resvg::{tiny_skia, usvg};
use smithay::input::pointer::CursorIcon;

// Cells in the AOSP sheet and their hotspots in the original 24 × 24 coordinates.
fn cell(icon: CursorIcon) -> (usize, [f32; 2]) {
    use CursorIcon::*;
    let center = [12., 12.];
    match icon {
        Pointer => (1, [9.5, 2.5]),
        Text => (2, [12., 11.]),
        VerticalText => (3, center),
        Crosshair => (4, center),
        Cell => (5, center),
        Grab => (6, [9.5, 4.5]),
        Grabbing => (7, [8.5, 7.5]),
        Move | AllScroll | AllResize => (8, center),
        EResize | WResize | EwResize | ColResize => (9, center),
        NResize | SResize | NsResize | RowResize => (10, center),
        NwResize | SeResize | NwseResize => (11, center),
        NeResize | SwResize | NeswResize => (12, center),
        ZoomIn => (13, [10.5, 9.5]),
        ZoomOut => (14, [10.5, 9.5]),
        ContextMenu => (15, [4.5, 3.5]),
        Help | DndAsk => (16, [4.5, 3.5]),
        Alias => (17, [11.5, 11.5]),
        Copy => (18, [8.5, 7.5]),
        NoDrop | NotAllowed => (19, [8.5, 7.5]),
        Progress | Wait => (20, center),
        _ => (0, [4.5, 3.5]),
    }
}

fn raster(size: u32, fill: [u8; 3], outline: [u8; 3]) -> Result<tiny_skia::Pixmap> {
    let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
    let svg = include_str!("../../../../third_party/aosp-cursors/cursors.svg")
        .replace("#ffffff", &hex(outline))
        .replace("currentColor", &hex(fill));
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default())?;
    let scale = size as f32 / 24.;
    let width = tree.size().width() as u32 / 24 * size;
    let mut pixels =
        tiny_skia::Pixmap::new(width, size).ok_or("invalid cursor sheet dimensions")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    // Both formats are premultiplied. The renderer expects BGRA bytes.
    for pixel in pixels.data_mut().as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(pixels)
}

pub(crate) struct Cursors(TextureRef);

impl Cursors {
    pub(super) fn new(renderer: &Renderer, fill: [u8; 3], outline: [u8; 3]) -> Result<Self> {
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(24)
            .clamp(1, 128);
        let pixels = raster(size, fill, outline)?;
        Ok(Self(renderer.upload_texture(
            pixels.width(),
            pixels.height(),
            TextureFormat::Argb8888Premultiplied,
            pixels.data(),
        )?))
    }

    pub(crate) fn tag(
        &self,
        texture: &TextureRef,
        pointer: [f64; 2],
        extent: [u32; 2],
        placed: &[DrawItem],
    ) -> Option<DrawItem> {
        let [x, y] = pointer.map(|p| p as f32);
        let [w, h] = texture.size().map(|n| n as f32);
        let right = extent[0] as f32 - w;
        let bottom = extent[1] as f32 - h;
        if right < 0. || bottom < 0. {
            return None;
        }
        // Prefer the pointer's tail. Flip at edges or when another tag is there.
        let offset = (self.0.size()[1] as f32 * 0.52).round();
        let xs = [x + offset, x - w - 7.];
        let ys = [y + offset, y - h - 7.];
        let (left, top) = ys
            .into_iter()
            .flat_map(|t| xs.map(|l| (l, t)))
            .find(|&(l, t)| {
                (0.0..=right).contains(&l)
                    && (0.0..=bottom).contains(&t)
                    && placed.iter().all(|item| {
                        let [a, b, c, d] = item.rect;
                        l + w <= a || a + c <= l || t + h <= b || b + d <= t
                    })
            })
            .unwrap_or_else(|| {
                let fit = |[after, before]: [f32; 2], max| {
                    if after <= max { after } else { before.max(0.) }
                };
                (fit(xs, right), fit(ys, bottom))
            });
        let frame = [left, top, w, h];
        let mut corners = [11.; 4];
        corners[usize::from(x > left + w * 0.5) + 2 * usize::from(y > top + h * 0.5)] = 0.;
        let mut item = DrawItem::new(frame, Content::Texture(texture.clone(), 1.));
        item.clip = Some(RoundedClip { frame, corners });
        Some(item)
    }

    pub(crate) fn item(&self, icon: CursorIcon, pointer: [f64; 2]) -> DrawItem {
        let (column, hotspot) = cell(icon);
        let [width, height] = self.0.size();
        let size = height as f32;
        let [x, y] = [0, 1].map(|i| pointer[i].floor() as f32 - (hotspot[i] * size / 24.).floor());
        let mut item = DrawItem::new([x, y, size, size], Content::Texture(self.0.clone(), 1.));
        let cells = f64::from(width / height);
        let start = column as f64 / cells;
        let end = (column + 1) as f64 / cells;
        item.crop([start, 0.], [end, 1.], [end, 1.]);
        item
    }
}
