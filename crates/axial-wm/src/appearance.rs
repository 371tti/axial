use axial_core::Appearance;
use axial_management::Palette;

pub const DEFAULT_UNFOCUSED_BORDER_COLOR: [f64; 3] = [0.32, 0.35, 0.40];

fn linear(v: f64) -> f32 {
    if v <= 0.04045 {
        (v / 12.92) as f32
    } else {
        ((v + 0.055) / 1.055).powf(2.4) as f32
    }
}

pub(super) fn unfocused_border(rgb: [f64; 3]) -> axial_core::Outline {
    axial_core::Outline {
        color: super::animation::tint(rgb.map(linear), 1.),
        shader: axial_core::ShaderId::DEFAULT,
    }
}

pub fn desktop_palette() -> Result<Palette, Box<dyn std::error::Error>> {
    Ok(Theme::from_settings(Appearance::read()?)
        .map(|t| t.palette)
        .unwrap_or_default())
}

pub fn fixed_palette(accent: Option<[f64; 3]>) -> Palette {
    Theme::fixed(accent).map(|t| t.palette).unwrap_or_default()
}

pub(super) struct Theme {
    pub palette: Palette,
    pub accent: [f32; 3],
    pub background: [f32; 4],
}

impl Theme {
    pub fn fixed(accent: Option<[f64; 3]>) -> Option<Self> {
        Self::from_settings(Appearance {
            accent,
            ..Default::default()
        })
    }

    pub fn from_settings(settings: Appearance) -> Option<Self> {
        if settings == Appearance::default() {
            return None;
        }
        let light = settings.light.unwrap_or(false);
        let (background, text) = match (light, settings.high_contrast) {
            (false, false) => ([0.07, 0.08, 0.10], [0.94, 0.95, 0.97]),
            (true, false) => ([0.97, 0.98, 0.99], [0.08, 0.10, 0.14]),
            (false, true) => ([0.; 3], [1.; 3]),
            (true, true) => ([1.; 3], [0.; 3]),
        };
        let accent = settings.accent.unwrap_or(if light {
            [0.04, 0.32, 0.70]
        } else {
            [0.43, 0.84, 0.98]
        });
        // The portal supplies no selection color. Keep text legible over the tint.
        let selection = std::array::from_fn(|i| background[i] * 0.72 + accent[i] * 0.28);
        Some(Self {
            accent: accent.map(linear),
            background: super::animation::tint(background.map(linear), 1.),
            palette: Palette {
                background,
                text,
                accent,
                selection,
            },
        })
    }
}
