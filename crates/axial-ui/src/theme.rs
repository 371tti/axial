//! The panel and settings share Material roles. Never write UI contrast adjustments to config.
use anti_webui::prelude::*;
use anti_webui_md3e::{ColorScheme, dynamic::Hct};
use axial_management::Palette;
use palette::{Srgb, color_difference::Wcag21RelativeContrast};

pub fn paint([r, g, b]: [f64; 3]) -> Color {
    Color::new(r as f32, g as f32, b as f32, 1.)
}

fn contrast(a: Color, b: Color) -> f32 {
    let rgb = |c: Color| Srgb::new(c.r, c.g, c.b);
    rgb(a.snapped()).relative_contrast(rgb(b.snapped()))
}

pub fn foreground(bg: Color) -> Color {
    if contrast(bg, Color::BLACK) > contrast(bg, Color::WHITE) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

// Find the nearest readable tone along the original Material hue and chroma.
// HCT reduces chroma only where the requested tone would otherwise leave sRGB.
fn adjust_tone(color: Color, against: &[Color], minimum: f32) -> Color {
    let ratio = |c| {
        against
            .iter()
            .map(|&bg| contrast(c, bg))
            .fold(f32::INFINITY, f32::min)
    };
    if ratio(color) >= minimum {
        return color;
    }
    let hct = Hct::from_color(color);
    let mut best = if ratio(Color::BLACK) > ratio(Color::WHITE) {
        Color::BLACK
    } else {
        Color::WHITE
    };
    let mut near = hct.tone();
    let mut far = if best == Color::BLACK { 0. } else { 100. };
    for _ in 0..9 {
        let tone = (near + far) * 0.5;
        let candidate = Hct::new(hct.hue(), hct.chroma(), tone).to_color();
        if ratio(candidate) >= minimum {
            best = candidate;
            far = tone;
        } else {
            near = tone;
        }
    }
    best
}

pub fn follow(palette: impl Fn() -> Palette + 'static) {
    effect(move || anti_webui_md3e::set_color_scheme(scheme(palette())));
}

fn scheme(palette: Palette) -> ColorScheme {
    let fg = paint(palette.text);
    let bg = adjust_tone(paint(palette.background), &[fg], 4.5);
    let high = adjust_tone(bg.mix(fg, 0.10), &[fg], 4.5);
    // Keep the selected row distinct even when the seed is almost the background.
    let tint = adjust_tone(bg.mix(paint(palette.selection), 0.54), &[bg], 1.4);
    let selected = adjust_tone(tint, &[fg], 4.5);
    let accent = adjust_tone(paint(palette.accent), &[bg, high, selected], 4.5);
    ColorScheme {
        primary: accent,
        on_primary: foreground(accent),
        surface: bg,
        surface_container: bg.mix(high, 0.55),
        surface_container_high: high,
        on_surface: fg,
        on_surface_variant: bg.mix(fg, 0.66),
        outline_variant: bg.mix(fg, 0.16),
        secondary_container: selected,
        ..ColorScheme::from_seed(accent, bg.g < fg.g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_readable_colors_and_correct_only_the_low_contrast_roles() {
        let mut p = Palette::default();
        assert_eq!(scheme(p).primary, paint(p.accent));
        for light in [false, true] {
            p.background = if light { [0.98; 3] } else { [0.04; 3] };
            p.text = if light { [0.08; 3] } else { [0.96; 3] };
            p.accent = p.background;
            p.selection = p.background;
            let c = scheme(p);
            assert_eq!(c.surface, paint(p.background));
            assert_eq!(c.on_surface, paint(p.text));
            assert!(contrast(c.secondary_container, c.surface) >= 1.4);
            for bg in [c.surface, c.surface_container_high, c.secondary_container] {
                assert!(contrast(c.primary, bg) >= 4.5);
            }
            assert!(contrast(c.primary, c.on_primary) >= 4.5);
        }
        p.background = p.text;
        let c = scheme(p);
        assert_eq!(c.on_surface, paint(p.text));
        assert!(contrast(c.surface, c.on_surface) >= 4.5);
    }
}
