use super::{Desktop, Renderer, Result, TextureFormat, TextureRef};
use smithay::input::pointer::CursorIcon;
use xcursor::{CursorTheme, parser::parse_xcursor_stream};

pub(crate) struct Cursor {
    pub texture: TextureRef,
    pub size: [u32; 2],
    pub hotspot: [u32; 2],
}

impl Desktop {
    // Resolve a theme icon only on its first request, never in the frame loop.
    pub fn load_cursor(&mut self, renderer: &Renderer, icon: CursorIcon) -> Result<()> {
        let std::collections::hash_map::Entry::Vacant(slot) = self.cursors.entry(icon) else {
            return Ok(());
        };
        let theme =
            CursorTheme::load(&std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into()));
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(24);
        let path = std::iter::once(icon.name())
            .chain(icon.alt_names().iter().copied())
            .find_map(|name| theme.load_icon(name));
        let Some(path) = path else {
            slot.insert(None);
            return Ok(());
        };
        let images = std::fs::File::open(&path).and_then(|mut f| parse_xcursor_stream(&mut f));
        let image = match images {
            Ok(frames) => frames.into_iter().min_by_key(|i| i.size.abs_diff(size)),
            Err(err) => {
                eprintln!("axial: cursor {}: {err}", path.display());
                None
            }
        };
        let cursor = if let Some(i) = image {
            // Xcursor stores premultiplied ARGB words in little-endian order.
            Some(Cursor {
                texture: renderer.upload_texture(
                    i.width,
                    i.height,
                    TextureFormat::Argb8888Premultiplied,
                    &i.pixels_rgba,
                )?,
                size: [i.width, i.height],
                hotspot: [i.xhot, i.yhot],
            })
        } else {
            None
        };
        slot.insert(cursor);
        Ok(())
    }
}
