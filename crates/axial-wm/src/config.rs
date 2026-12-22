//! The on-disk schema is also the settings editor's draft and the reload snapshot.
use crate::{AnimationConfig, AxialWm, DEFAULT_GRID, Length, Policy, ShaderConfig, Shortcuts};
use axial_core::{Decorations, KeyboardConfig, Options, Reload, WindowManager};
use serde::{Deserialize, Serialize};
use std::{error::Error, fs, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Fixed,
    Relative,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ime {
    Fcitx5,
    Ibus,
    Inherit,
}

// Keep serde defaults beside each field, including nested settings.
macro_rules! defaults {
    ($name:ident { $($(#[$attr:meta])* $field:ident : $ty:ty = $value:expr;)* }) => {
        #[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name {
            $($(#[$attr])* pub $field: $ty,)*
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $value,)* }
            }
        }
    };
}
pub(super) use defaults;

// Each top-level field must also declare when a change can take effect.
macro_rules! settings {
    ($($field:ident : $ty:ty = $default:expr => $mode:ident;)*) => {
        defaults!(Config { $($field: $ty = $default;)* });

        impl Config {
            fn reconcile(&self, next: &mut Self) -> (Vec<&'static str>, Vec<&'static str>) {
                let (mut live, mut restart) = (Vec::new(), Vec::new());
                $(if self.$field != next.$field {
                    if Update::$mode.live(self.capture) {
                        live.push(stringify!($field));
                    } else {
                        next.$field.clone_from(&self.$field);
                        restart.push(stringify!($field));
                    }
                })*
                (live, restart)
            }
        }
    };
}

enum Update {
    Restart,
    Live,
    Capture,
}

impl Update {
    fn live(self, capture: bool) -> bool {
        match self {
            Self::Restart => false,
            Self::Live => true,
            Self::Capture => capture,
        }
    }
}

settings! {
    decorations: Decorations = Decorations::default() => Restart;
    ime: Ime = Ime::Fcitx5 => Restart;
    shell: Vec<String> = Vec::new() => Restart;
    shell_helpers: Vec<PathBuf> = Vec::new() => Restart;
    clipboard_helpers: Vec<PathBuf> = Vec::new() => Restart;
    rotations: std::collections::BTreeMap<String, u16> = Default::default() => Restart;
    grid: [u32; 2] = DEFAULT_GRID => Restart;
    preallocated_seats: usize = 1 => Restart;
    xwayland: bool = false => Restart;
    capture: bool = true => Restart;

    single_seat_apps: Vec<PathBuf> = Vec::new() => Live;
    theme: Theme = Theme::Fixed => Live;
    accent: Option<[f64; 3]> = None => Live;
    unfocused_border_color: Option<[f64; 3]> = Some(crate::DEFAULT_UNFOCUSED_BORDER_COLOR) => Live;
    window_corner_radius: u8 = crate::DEFAULT_CORNER_RADIUS => Live;
    shortcuts: Shortcuts = Shortcuts::default() => Live;
    terminal: Vec<String> = vec!["konsole".into(), "--separate".into()] => Live;
    initial_size: [Length; 2] = [Length::Vw(50), Length::Vh(100)] => Live;
    initial_position: crate::InitialPosition = Default::default() => Live;
    animation: AnimationConfig = AnimationConfig::default() => Live;
    thumbnail_fps: Option<u8> = None => Live;

    mcp: bool = true => Capture;
    rd_server: Option<std::net::IpAddr> = None => Capture;

    keyboard: KeyboardConfig = KeyboardConfig::default() => Live;
    shaders: ShaderConfig = ShaderConfig::default() => Live;
}

pub(super) fn valid_command(argv: &[String]) -> bool {
    argv.first()
        .is_some_and(|program| !program.trim().is_empty())
        && !argv.iter().any(|arg| arg.contains('\0'))
}

impl Config {
    pub fn prepare(
        &self,
        mut next: Self,
        wm: &AxialWm,
    ) -> Result<(Self, Policy, Reload), Box<dyn Error>> {
        // Validate the complete candidate before keeping the live subset.
        let mut options = Options::default();
        let mut candidate = next.apply(&mut options)?;
        next.keyboard.check_keymap()?;
        let (mut changed, restart) = self.reconcile(&mut next);
        candidate.grid = next.grid;
        if next.shaders == self.shaders && candidate.shaders() != wm.shaders() {
            changed.push("shaders");
        }
        let report = Reload {
            single_seat_apps: options.single_seat_apps,
            changed,
            restart,
            warning: None,
            thumbnail_fps: next.thumbnail_fps,
            mcp: next.capture && next.mcp,
            rd_server: next.rd_server,
        };
        Ok((next, candidate, report))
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

    pub fn apply(&self, options: &mut Options) -> Result<Policy, Box<dyn Error>> {
        self.validate_colors()?;
        if !self.shell.is_empty() && !valid_command(&self.shell) {
            return Err("shell needs an executable followed by optional arguments".into());
        }
        if self.shell.is_empty() && !self.shell_helpers.is_empty() {
            return Err("shell_helpers requires a shell command".into());
        }
        for (name, paths, files) in [
            (
                "shell_helpers",
                &self.shell_helpers,
                &mut options.shell_helpers,
            ),
            (
                "clipboard_helpers",
                &self.clipboard_helpers,
                &mut options.clipboard_helpers,
            ),
            (
                "single_seat_apps",
                &self.single_seat_apps,
                &mut options.single_seat_apps,
            ),
        ] {
            for path in paths {
                use std::os::unix::fs::MetadataExt;
                let file =
                    fs::metadata(path).map_err(|e| format!("{name}: {}: {e}", path.display()))?;
                if !path.is_absolute() || !file.is_file() || file.mode() & 0o111 == 0 {
                    return Err(format!(
                        "{name} requires absolute executable paths: {}",
                        path.display()
                    )
                    .into());
                }
                files.push(file);
            }
        }
        for (name, degrees) in &self.rotations {
            use axial_core::OutputTransform;
            let rotation = match degrees {
                0 => OutputTransform::Normal,
                90 => OutputTransform::_90,
                180 => OutputTransform::_180,
                270 => OutputTransform::_270,
                _ => return Err(format!("rotations.{name} must be 0, 90, 180 or 270").into()),
            };
            options.rotations.insert(name.clone(), rotation);
        }
        if self.rd_server.is_some() && !self.capture {
            return Err("rd_server requires capture: true".into());
        }
        options.capture = self.capture;
        options.mcp = self.capture && self.mcp;
        options.xwayland = self.xwayland;
        options.rd_server = self.rd_server;
        options.thumbnail_fps = self.thumbnail_fps;
        options.preallocated_seats = self.preallocated_seats;
        options.shell = self.shell.iter().map(Into::into).collect();
        options.decorations = self.decorations;
        options.keyboard.clone_from(&self.keyboard);
        options.im_module = match self.ime {
            Ime::Fcitx5 => Some("fcitx".into()),
            Ime::Ibus => Some("ibus".into()),
            Ime::Inherit => None,
        };
        Ok(Policy::compile(self)?)
    }
}
