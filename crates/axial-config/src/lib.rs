//! Settings shared by the session and its editor. No window manager or graphics backend.

use serde::Deserialize;
use std::{
    error::Error,
    num::NonZeroU32,
    path::PathBuf,
    time::{Duration, Instant},
};

pub mod appearance;
pub mod bindings;
pub mod display;
#[cfg(feature = "edit")]
pub mod edit;
pub mod keys;
mod physical;
#[cfg(feature = "yaml")]
pub mod wmc;

pub use axial_management::{Decorations, InitialPosition, KeyboardConfig, Length, McpDefaults};
pub use bindings::{KeyAction, Media, Shortcuts};
pub use physical::*;

pub const DEFAULT_UNFOCUSED_BORDER_COLOR: [f64; 3] = [0.32, 0.35, 0.40];
pub const DEFAULT_CORNER_RADIUS: u8 = 10;
pub const DEFAULT_GRID: [u32; 2] = [120, 135];

/// The first configured output is primary. Coordinates are in the shared World.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutputConfig {
    pub connector: String,
    pub hz: Option<NonZeroU32>,
    pub origin: Option<[i64; 2]>,
    #[serde(default = "sync_enabled")]
    pub sync: bool,
    #[serde(default)]
    pub sync_priority: i32,
    pub sync_period_us: Option<NonZeroU32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientScheduling {
    #[default]
    Immediate,
    Spread,
    Batch,
    Hybrid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClientSync {
    pub sync: bool,
    pub sync_period_us: Option<NonZeroU32>,
}

impl Default for ClientSync {
    fn default() -> Self {
        Self {
            sync: true,
            sync_period_us: None,
        }
    }
}

fn client_rules<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<std::collections::BTreeMap<String, ClientSync>, D::Error> {
    let rules = std::collections::BTreeMap::<String, ClientSync>::deserialize(input)?;
    if rules.keys().any(|id| id.trim().is_empty()) {
        return Err(serde::de::Error::custom(
            "client_sync requires a nonempty app ID or X11 class",
        ));
    }
    Ok(rules)
}

fn sync_enabled() -> bool {
    true
}

impl OutputConfig {
    /// A pending connector change must never retime a different live screen.
    pub fn update_sync(active: &mut [Self], saved: &[Self]) {
        for output in active {
            if let Some(next) = saved.iter().find(|o| o.connector == output.connector) {
                output.sync = next.sync;
                output.sync_priority = next.sync_priority;
                output.sync_period_us = next.sync_period_us;
            }
        }
    }

    pub fn new(connector: String) -> Self {
        Self {
            connector,
            hz: None,
            origin: None,
            sync: sync_enabled(),
            sync_priority: 0,
            sync_period_us: None,
        }
    }
}

/// The timing settings which can be tried together without changing a display mode.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scheduling {
    pub mode: ClientScheduling,
    #[serde(deserialize_with = "client_rules")]
    pub clients: std::collections::BTreeMap<String, ClientSync>,
    pub margin_us: NonZeroU32,
    pub outputs: Vec<OutputConfig>,
}

impl Default for Scheduling {
    fn default() -> Self {
        Self {
            mode: ClientScheduling::default(),
            clients: Default::default(),
            margin_us: NonZeroU32::new(100).expect("the default frame margin must be nonzero"),
            outputs: Vec::new(),
        }
    }
}

impl Config {
    /// CLI layouts and headless sessions ignore saved connector clocks.
    pub fn scheduling(&self, use_saved_outputs: bool) -> Scheduling {
        Scheduling {
            mode: self.client_scheduling,
            clients: self.client_sync.clone(),
            margin_us: self.frame_margin_us,
            outputs: if use_saved_outputs {
                self.outputs.clone()
            } else {
                Vec::new()
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ime {
    Fcitx5,
    Ibus,
    Inherit,
}

#[derive(serde::Serialize, Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShaderConfig {
    pub window_border: Option<std::path::PathBuf>,
    pub viewport_border: Option<std::path::PathBuf>,
    pub grid: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnimationConfig {
    pub duration_ms: u16,
    pub easing: [f32; 4],
    pub mod_zoom: f64,
    pub grid_opacity: f32,
}

impl Default for AnimationConfig {
    fn default() -> Self {
        Self {
            duration_ms: 150,
            easing: [0.25, 1., 0.5, 1.],
            mod_zoom: 0.90,
            grid_opacity: 0.06,
        }
    }
}

impl AnimationConfig {
    pub fn progress(self, start: Instant, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(start);
        let duration = Duration::from_millis(self.duration_ms.into());
        if elapsed >= duration {
            return 1.;
        }
        elapsed.as_secs_f64() / duration.as_secs_f64()
    }

    pub fn sample(self, start: Instant, now: Instant) -> Option<f32> {
        let t = self.parameter(self.progress(start, now))?;
        let s = 1. - t;
        let [_, y1, _, y2] = self.easing;
        Some(3. * s * t * (s * y1 + t * y2) + t * t * t)
    }

    pub fn parameter(self, time: f64) -> Option<f32> {
        if time == 1. {
            return None;
        }
        let [x1, _, x2, _] = self.easing;
        // Solve x(t) once per active transition. Bisection also handles zero
        // derivatives at the endpoints and at t=0.5 for x1=1, x2=0.
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..24 {
            let t = (lo + hi) * 0.5;
            let s = 1. - t;
            let x = 3. * s * t * (s * f64::from(x1) + t * f64::from(x2)) + t * t * t;
            if x == time {
                lo = t;
                break;
            } else if x < time {
                lo = t;
            } else {
                hi = t;
            }
        }
        Some(lo as f32)
    }

    pub fn validate(self) -> Result<(), String> {
        if self.duration_ms > 2000 {
            return Err("animation.duration_ms must be between 0 and 2000".into());
        }
        let [x1, y1, x2, y2] = self.easing;
        if ![x1, x2].iter().all(|x| (0.0..=1.).contains(x)) || !y1.is_finite() || !y2.is_finite() {
            return Err(
                "animation.easing must be [x1, y1, x2, y2] with x in 0..=1 and finite y".into(),
            );
        }
        if !(0.05..=1.).contains(&self.mod_zoom) {
            return Err("animation.mod_zoom must be between 0.05 and 1".into());
        }
        if !(0.0..=1.).contains(&self.grid_opacity) {
            return Err("animation.grid_opacity must be between 0 and 1".into());
        }
        Ok(())
    }
}

pub const EXAMPLE: &str = include_str!("../../../config.yaml");

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Fixed,
    Relative,
}

#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub gpu: Option<PathBuf>,
    // The editor writes outputs and initial_size directly as YAML sequences.
    #[serde(skip_serializing)]
    pub outputs: Vec<OutputConfig>,
    pub rotations: std::collections::BTreeMap<String, u16>,
    pub subpixel: std::collections::BTreeMap<String, display::Subpixel>,
    pub decorations: Decorations,
    pub physical_seats: Vec<PhysicalSeat>,
    pub keyboard: KeyboardConfig,
    pub ime: Ime,
    pub terminal: Vec<String>,
    pub shell: Vec<String>,
    pub shell_helpers: Vec<PathBuf>,
    pub clipboard_helpers: Vec<PathBuf>,
    pub single_seat_apps: Vec<PathBuf>,
    pub theme: Theme,
    pub accent: Option<[f64; 3]>,
    pub unfocused_border_color: Option<[f64; 3]>,
    pub window_corner_radius: u8,
    pub capture: bool,
    pub mcp: bool,
    pub mcp_defaults: McpDefaults,
    pub xwayland: bool,
    pub rd_server: Option<std::net::IpAddr>,
    pub preallocated_seats: usize,
    pub client_scheduling: ClientScheduling,
    #[serde(deserialize_with = "client_rules")]
    pub client_sync: std::collections::BTreeMap<String, ClientSync>,
    pub frame_margin_us: NonZeroU32,
    pub thumbnail_fps: Option<u8>,
    pub grid: [u32; 2],
    #[serde(skip_serializing)]
    pub initial_size: [Length; 2],
    pub initial_position: InitialPosition,
    pub shortcuts: Shortcuts,
    pub animation: AnimationConfig,
    pub shaders: ShaderConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            decorations: Decorations::default(),
            physical_seats: vec![Default::default()],
            keyboard: KeyboardConfig::default(),
            ime: Ime::Fcitx5,
            terminal: vec!["konsole".into(), "--separate".into()],
            shell: Vec::new(),
            shell_helpers: Vec::new(),
            clipboard_helpers: Vec::new(),
            single_seat_apps: Vec::new(),
            theme: Theme::Fixed,
            accent: None,
            unfocused_border_color: Some(DEFAULT_UNFOCUSED_BORDER_COLOR),
            window_corner_radius: DEFAULT_CORNER_RADIUS,
            capture: true,
            mcp: true,
            mcp_defaults: McpDefaults::default(),
            xwayland: false,
            rd_server: None,
            gpu: None,
            outputs: Vec::new(),
            rotations: Default::default(),
            subpixel: Default::default(),
            preallocated_seats: 16,
            client_scheduling: ClientScheduling::default(),
            client_sync: Default::default(),
            frame_margin_us: Scheduling::default().margin_us,
            thumbnail_fps: None,
            grid: DEFAULT_GRID,
            initial_size: [Length::Vw(50), Length::Vh(100)],
            initial_position: Default::default(),
            shortcuts: Shortcuts::default(),
            animation: AnimationConfig::default(),
            shaders: ShaderConfig::default(),
        }
    }
}

#[cfg(feature = "yaml")]
pub fn user_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("axial/config.yaml"))
}

impl Config {
    #[cfg(feature = "yaml")]
    pub fn load(
        path: Option<&std::path::Path>,
        required: bool,
    ) -> Result<(Self, String), Box<dyn Error>> {
        let Some(path) = path else {
            return Ok((Self::default(), "built-in defaults".into()));
        };
        let label = path.display().to_string();
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut config: Self =
                    serde_saphyr::from_str(&text).map_err(|e| format!("{label}: {e}"))?;
                let shaders = &mut config.shaders;
                for file in [
                    &mut shaders.window_border,
                    &mut shaders.viewport_border,
                    &mut shaders.grid,
                ]
                .into_iter()
                .flatten()
                {
                    *file = path
                        .parent()
                        .expect("a readable configuration file has a parent directory")
                        .join(&*file);
                }
                Ok((config, label))
            }
            Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => Ok((
                Self::default(),
                format!("built-in defaults, {label} not found"),
            )),
            Err(e) => Err(format!("{label}: {e}").into()),
        }
    }

    /// Invariants shared by the settings editor and session startup.
    /// Commands and backend-specific resources are checked when applying the file.
    pub fn validate_shared(&self) -> Result<(), Box<dyn Error>> {
        self.validate_colors()?;
        self.mcp_defaults.validate()?;
        validate_physical_seats(&self.physical_seats)?;
        Ok(())
    }

    pub fn validate_colors(&self) -> Result<(), Box<dyn Error>> {
        for (name, color) in [
            ("accent", self.accent),
            ("unfocused_border_color", self.unfocused_border_color),
        ] {
            if color.is_some_and(|rgb| rgb.into_iter().any(|v| !(0.0..=1.0).contains(&v))) {
                return Err(format!("{name} must contain three RGB values in 0..=1").into());
            }
        }
        Ok(())
    }
}
