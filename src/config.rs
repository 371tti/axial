use std::{error::Error, fs, io, path::PathBuf};

use axial_core::{Decorations, KeyboardConfig, Options};
use axial_wm::{AnimationConfig, AxialWm, DEFAULT_GRID, Length, ShaderConfig, Shortcuts};
use serde::Deserialize;

pub const EXAMPLE: &str = include_str!("../config.yaml");

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    Fixed,
    Relative,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    rotations: std::collections::BTreeMap<String, u16>,
    decorations: Decorations,
    keyboard: KeyboardConfig,
    ime: Ime,
    terminal: Vec<String>,
    shell: Vec<String>,
    shell_helpers: Vec<PathBuf>,
    clipboard_helpers: Vec<PathBuf>,
    theme: Theme,
    pub capture: bool,
    xwayland: bool,
    rd_server: Option<std::net::IpAddr>,
    preallocated_seats: usize,
    pub thumbnail_fps: Option<u8>,
    pub grid: [u32; 2],
    initial_size: [Length; 2],
    pub shortcuts: Shortcuts,
    animation: AnimationConfig,
    shaders: ShaderConfig,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Ime {
    Fcitx5,
    Ibus,
    Inherit,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            decorations: Decorations::default(),
            keyboard: KeyboardConfig::default(),
            ime: Ime::Fcitx5,
            terminal: vec!["konsole".into(), "--separate".into()],
            shell: Vec::new(),
            shell_helpers: Vec::new(),
            clipboard_helpers: Vec::new(),
            theme: Theme::Fixed,
            capture: true,
            xwayland: false,
            rd_server: None,
            rotations: Default::default(),
            preallocated_seats: 1,
            thumbnail_fps: None,
            grid: DEFAULT_GRID,
            initial_size: [Length::Vw(50), Length::Vh(100)],
            shortcuts: Shortcuts::default(),
            animation: AnimationConfig::default(),
            shaders: ShaderConfig::default(),
        }
    }
}

pub fn user_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("axial/config.yaml"))
}

impl Config {
    pub fn load(
        path: Option<&std::path::Path>,
        required: bool,
    ) -> Result<(Self, String), Box<dyn Error>> {
        let Some(path) = path else {
            return Ok((Self::default(), "built-in defaults".into()));
        };
        let label = path.display().to_string();
        match fs::read_to_string(path) {
            Ok(text) => {
                let mut config: Self =
                    serde_saphyr::from_str(&text).map_err(|e| format!("{label}: {e}"))?;
                let shaders = &mut config.shaders;
                for file in [
                    &mut shaders.focus_border,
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
            Err(e) if !required && e.kind() == io::ErrorKind::NotFound => Ok((
                Self::default(),
                format!("built-in defaults, {label} not found"),
            )),
            Err(e) => Err(format!("{label}: {e}").into()),
        }
    }

    pub fn reload(
        &mut self,
        next: Self,
        wm: &mut AxialWm,
    ) -> Result<Vec<&'static str>, Box<dyn Error>> {
        macro_rules! changed {
            ($($key:ident),+ $(,)?) => {
                [$((self.$key != next.$key).then_some(stringify!($key))),+]
                    .into_iter().flatten().collect::<Vec<_>>()
            };
        }
        let restart = changed!(
            decorations,
            keyboard,
            ime,
            shell,
            shell_helpers,
            clipboard_helpers,
            rotations,
            grid,
            shaders,
            preallocated_seats,
            rd_server,
            xwayland,
            capture,
        );
        if !restart.is_empty() {
            return Err(format!("Restart Axial to apply: {}", restart.join(", ")).into());
        }
        let changed = changed!(
            theme,
            shortcuts,
            terminal,
            initial_size,
            animation,
            thumbnail_fps
        );
        if !changed.is_empty() {
            wm.reconfigure(
                next.shortcuts.clone(),
                next.terminal.clone(),
                next.animation,
                next.initial_size,
            )?;
            wm.follow_appearance(next.theme == Theme::Relative);
            *self = next;
        }
        Ok(changed)
    }

    pub fn apply(self, options: &mut Options) -> Result<AxialWm, Box<dyn Error>> {
        if self.shell.first().is_some_and(|s| s.trim().is_empty())
            || self.shell.iter().any(|s| s.contains('\0'))
        {
            return Err("shell needs an executable followed by optional arguments".into());
        }
        if self.shell.is_empty() && !self.shell_helpers.is_empty() {
            return Err("shell_helpers requires a shell command".into());
        }
        for (name, paths, files) in [
            (
                "shell_helpers",
                self.shell_helpers,
                &mut options.shell_helpers,
            ),
            (
                "clipboard_helpers",
                self.clipboard_helpers,
                &mut options.clipboard_helpers,
            ),
        ] {
            for path in paths {
                use std::os::unix::fs::MetadataExt;
                let file =
                    fs::metadata(&path).map_err(|e| format!("{name}: {}: {e}", path.display()))?;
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
        for (name, degrees) in self.rotations {
            use axial_core::OutputTransform;
            let rotation = match degrees {
                0 => OutputTransform::Normal,
                90 => OutputTransform::_90,
                180 => OutputTransform::_180,
                270 => OutputTransform::_270,
                _ => return Err(format!("rotations.{name} must be 0, 90, 180 or 270").into()),
            };
            options.rotations.insert(name, rotation);
        }
        if self.rd_server.is_some() && !self.capture {
            return Err("rd_server requires capture: true".into());
        }
        options.capture = self.capture;
        options.xwayland = self.xwayland;
        options.rd_server = self.rd_server;
        options.thumbnail_fps = self.thumbnail_fps;
        options.preallocated_seats = self.preallocated_seats;
        options.shell = self.shell.into_iter().map(Into::into).collect();
        options.decorations = self.decorations;
        options.keyboard = self.keyboard;
        options.im_module = match self.ime {
            Ime::Fcitx5 => Some("fcitx".into()),
            Ime::Ibus => Some("ibus".into()),
            Ime::Inherit => None,
        };
        let mut wm = AxialWm::new(
            self.shortcuts,
            self.grid,
            self.initial_size,
            self.terminal,
            self.animation,
            self.shaders,
        )?;
        wm.follow_appearance(self.theme == Theme::Relative);
        Ok(wm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printed_configuration_matches_the_built_in_defaults() {
        let example: Config =
            serde_saphyr::from_str(EXAMPLE).expect("bundled configuration must parse");
        assert_eq!(example, Config::default());
        let mut options = Options::default();
        example
            .apply(&mut options)
            .expect("default configuration must apply");
        assert_eq!(options.im_module.as_deref(), Some("fcitx".as_ref()));
        options
            .keyboard
            .check_keymap()
            .expect("valid default keymap");
    }

    #[test]
    fn editing_one_shortcut_or_keyboard_field_preserves_the_rest() {
        let config: Config = serde_saphyr::from_str(
            "shortcuts: {terminal: Ctrl+Alt+T}\nkeyboard: {repeat_rate: 0}\nime: inherit",
        )
        .expect("valid partial configuration");
        assert_eq!(config.shortcuts.terminal, "Ctrl+Alt+T");
        assert_eq!(config.shortcuts.pan, "Mod");
        let mut options = Options::default();
        config
            .apply(&mut options)
            .expect("partial configuration must apply");
        assert_eq!(options.keyboard.repeat_rate, 0);
        assert_eq!(options.keyboard.repeat_delay_ms, 600);
        assert!(options.im_module.is_none());
    }

    #[test]
    fn startup_dimensions_accept_mixed_wmc_units() {
        let parsed: Config =
            serde_saphyr::from_str("initial_size: [8, full]").expect("cells and full");
        assert_eq!(parsed.initial_size, [Length::Cells(8), Length::Full]);
        let parsed: Config = serde_saphyr::from_str("initial_size: [960px, 75vh]")
            .expect("pixels and viewport units");
        assert_eq!(parsed.initial_size, [Length::Pixels(960), Length::Vh(75)]);
    }

    #[test]
    fn reload_compares_against_the_last_successful_update() {
        let mut active = Config::default();
        let mut wm = active
            .clone()
            .apply(&mut Options::default())
            .expect("valid defaults");
        let mut next = active.clone();
        next.animation.duration_ms = 99;
        assert_eq!(
            active.reload(next.clone(), &mut wm).expect("update"),
            ["animation"]
        );
        next.grid = [24, 24];
        next.terminal = vec!["foot".into()];
        let error = active
            .reload(next, &mut wm)
            .expect_err("grid needs a restart");
        assert!(error.to_string().contains("grid"));

        let original = Config::default();
        assert_eq!(
            active.reload(original.clone(), &mut wm).expect("revert"),
            ["animation"]
        );
        assert!(
            active
                .reload(original, &mut wm)
                .expect("no change")
                .is_empty()
        );
    }

    #[test]
    fn invalid_settings_never_silently_revert_to_defaults() {
        for text in [
            "shortcuts: {teminal: Mod+Enter}",
            "ime: fcitx5\nime: ibus",
            "keyboard: {repeat_rate: -1}",
            "grid: [0, 32]",
            "initial_size: [50%, 100vh]",
            "initial_size: [-1, full]",
            "initial_size: [10px]",
            "animation: {mod_zoom: 0}",
            "animation: {grid_opacity: .nan}",
            "animation: {duration_ms: 2001}",
            "animation: {easing: [0, 1, 1]}",
            "animation: {easing: [-0.1, 1, 1, 1]}",
            "animation: {easing: [0, 1, 1.1, 1]}",
            "animation: {easing: [0, .nan, 1, 1]}",
            "terminal: []",
            "shell_helpers: [/bin/sh]",
            "clipboard_helpers: [/]",
            "shell: [dms, run]\nshell_helpers: [/]",
            "rd_server: localhost",
            "capture: false\nrd_server: 127.0.0.1",
            "shortcuts: {terminal: Mod+Q}",
        ] {
            if let Ok(config) = serde_saphyr::from_str::<Config>(text) {
                let mut options = Options::default();
                assert!(
                    config.apply(&mut options).is_err() || options.keyboard.check_keymap().is_err(),
                    "accepted {text}",
                );
            }
        }
    }
}
