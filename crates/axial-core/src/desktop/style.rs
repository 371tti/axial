use super::{Renderer, Result, TextureFormat, TextureRef, cursor::Cursors};
use axial_renderer::{Content, DrawItem};
use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface, LineCap, LineJoin};
use palette::{FromColor, Oklch, Srgb};

#[derive(Clone, Copy)]
pub(crate) enum ViewportIcon {
    Physical,
    Mcp,
    Remote,
    Virtual,
}

pub(crate) struct ViewStyle {
    pub color: [f32; 3],
    pub cursors: Cursors,
    tabs: TextureRef,
}

// Consecutive IDs are separated by the golden angle. Opening or closing a
// viewport must never change the colors of those already on screen.
fn accent(id: usize, rgb: [f64; 3]) -> [u8; 3] {
    let rgb = Srgb::from(rgb);
    let rotated = if id == 0 {
        rgb
    } else {
        let mut color = Oklch::from_color(rgb);
        // A neutral theme has no visible hue to rotate.
        if color.chroma < 0.02 {
            color.chroma = 0.08;
            color.l = color.l.clamp(0.45, 0.85);
        }
        color.hue += id as f64 * 137.507764;
        Srgb::from_color(color)
    };
    rotated.into_format::<u8>().into()
}

impl ViewStyle {
    pub(crate) fn new(
        renderer: &Renderer,
        id: usize,
        name: &str,
        icon: ViewportIcon,
        (family, palette): (&str, axial_management::Palette),
    ) -> Result<Self> {
        let fill = accent(id, palette.accent);
        let [r, g, b] = Srgb::from(fill).into_linear::<f32>().into();
        let ink = if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.18 {
            [6, 24, 36]
        } else {
            [250, 252, 255]
        };
        let mut tabs = tabs(family, name, icon, fill, ink)?;
        Ok(Self {
            color: [r, g, b],
            cursors: Cursors::new(renderer, fill, ink)?,
            tabs: renderer.upload_texture(
                tabs.width() as u32,
                tabs.height() as u32,
                TextureFormat::Argb8888Premultiplied,
                &tabs.data()?,
            )?,
        })
    }

    pub(crate) fn tab(
        &self,
        frame: [f64; 4],
        extent: [u32; 2],
        placed: &[DrawItem],
        opacity: f32,
    ) -> Option<DrawItem> {
        let width = self.tabs.size()[0] as f64;
        let (rect, below) = placement(frame, width, extent, placed)?;
        let mut item = DrawItem::new(rect, Content::Texture(self.tabs.clone(), opacity));
        let y = if below { 0.5 } else { 0. };
        item.crop([0., y], [1., y + 0.5], [1., y + 0.5]);
        Some(item)
    }
}

const HEIGHT: f64 = 36.;
const TAIL: f64 = 13.;

fn placement(
    [x, y, w, h]: [f64; 4],
    width: f64,
    extent: [u32; 2],
    placed: &[DrawItem],
) -> Option<([f32; 4], bool)> {
    let right = extent[0] as f64 - width;
    let bottom = extent[1] as f64 - HEIGHT;
    if right < 0. || bottom < 0. {
        return None;
    }
    let left = x.round().clamp(0., right);
    let above = (left, y.round() - HEIGHT + 1., false);
    let below = (
        (x + w - width).round().clamp(0., right),
        (y + h).round() - 1.,
        true,
    );
    // When both edges are clipped, stack along the visible inside edge.
    let inside =
        (0..=placed.len()).map(|i| (left, y.round().max(0.) + i as f64 * (HEIGHT + 2.), true));
    [above, below]
        .into_iter()
        .chain(inside)
        .find_map(|(x, y, inverted)| {
            if !(0.0..=bottom).contains(&y) {
                return None;
            }
            let [x, y, w, h] = [x, y, width, HEIGHT].map(|n| n as f32);
            let free = placed.iter().all(|item| {
                let [a, b, c, d] = item.rect;
                x + w <= a || a + c <= x || y + h <= b || b + d <= y
            });
            free.then_some(([x, y, w, h], inverted))
        })
}

// Cache both orientations in one image. Only the silhouette flips; the
// lettering and glyph stay upright when attached to the lower right.
fn tabs(
    family: &str,
    name: &str,
    icon: ViewportIcon,
    fill: [u8; 3],
    ink: [u8; 3],
) -> Result<ImageSurface> {
    let metrics = Context::new(&ImageSurface::create(Format::ARgb32, 1, 1)?)?;
    metrics.select_font_face(family, FontSlant::Normal, FontWeight::Normal);
    metrics.set_font_size(17.);
    let font = metrics.scaled_font();
    let text = font.text_extents(name);
    let body = (text.x_bearing() + text.width())
        .max(text.x_advance())
        .ceil()
        + 56.;
    let width = body + TAIL;
    let image = ImageSurface::create(Format::ARgb32, width as i32, 2 * HEIGHT as i32)?;
    let ctx = Context::new(&image)?;
    ctx.set_scaled_font(&font);
    let color = |rgb: [u8; 3]| {
        let [r, g, b] = rgb.map(|v| f64::from(v) / 255.);
        ctx.set_source_rgb(r, g, b);
    };
    for inverted in [false, true] {
        ctx.save()?;
        if inverted {
            ctx.translate(width, HEIGHT * 2.);
            ctx.scale(-1., -1.);
        }
        color(fill);
        ctx.move_to(0., HEIGHT);
        ctx.line_to(0., 16.);
        ctx.curve_to(0., 5., 5., 0., 16., 0.);
        ctx.line_to(body - 16., 0.);
        ctx.curve_to(body - 5., 0., body, 5., body, 16.);
        ctx.line_to(body, HEIGHT - TAIL);
        ctx.curve_to(body, HEIGHT - 4., body + 4., HEIGHT, width, HEIGHT);
        ctx.close_path();
        ctx.fill()?;
        ctx.restore()?;
        ctx.save()?;
        if inverted {
            ctx.translate(TAIL, HEIGHT);
        }
        color(ink);
        ctx.move_to(42., 24.);
        ctx.show_text(name)?;
        ctx.translate(11., 6.);
        icon.draw(&ctx)?;
        ctx.restore()?;
    }
    Ok(image)
}

impl ViewportIcon {
    fn draw(self, ctx: &Context) -> Result<()> {
        ctx.set_line_width(2.);
        ctx.set_line_cap(LineCap::Round);
        ctx.set_line_join(LineJoin::Round);
        match self {
            Self::Physical | Self::Remote => {
                ctx.rectangle(3., 5., 18., 12.);
                ctx.move_to(9., 20.);
                ctx.line_to(15., 20.);
                ctx.move_to(12., 17.);
                ctx.line_to(12., 20.);
                if matches!(self, Self::Remote) {
                    ctx.move_to(8., 13.);
                    ctx.curve_to(9., 10., 11., 10., 15., 10.);
                    ctx.move_to(13., 8.);
                    ctx.line_to(16., 10.);
                    ctx.line_to(13., 13.);
                }
            }
            Self::Mcp => {
                ctx.rectangle(4., 7., 16., 12.);
                for x in [9., 15.] {
                    ctx.move_to(x, 12.);
                    ctx.line_to(x, 14.);
                }
                ctx.move_to(12., 7.);
                ctx.line_to(12., 3.);
                ctx.move_to(2., 11.);
                ctx.line_to(2., 15.);
                ctx.move_to(22., 11.);
                ctx.line_to(22., 15.);
            }
            Self::Virtual => {
                ctx.rectangle(7., 4., 14., 12.);
                ctx.move_to(3., 8.);
                ctx.line_to(3., 20.);
                ctx.line_to(17., 20.);
            }
        }
        ctx.stroke()?;
        Ok(())
    }
}
