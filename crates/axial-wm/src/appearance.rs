use axial_config::appearance::Appearance;
use axial_management::Palette;

fn linear(v: f64) -> f32 {
    if v <= 0.04045 {
        (v / 12.92) as f32
    } else {
        ((v + 0.055) / 1.055).powf(2.4) as f32
    }
}

pub(super) fn border_color(rgb: [f64; 3]) -> [f32; 4] {
    super::animation::tint(rgb.map(linear), 1.)
}

pub(super) struct Theme {
    pub palette: Palette,
    pub accent: [f32; 3],
    pub background: [f32; 4],
}

impl Theme {
    pub fn fixed(accent: Option<[f64; 3]>) -> Option<Self> {
        Self::from_settings(Appearance::fixed(accent))
    }

    pub fn from_settings(settings: Appearance) -> Option<Self> {
        let palette = settings.palette()?;
        Some(Self {
            accent: palette.accent.map(linear),
            background: super::animation::tint(palette.background.map(linear), 1.),
            palette,
        })
    }
}
