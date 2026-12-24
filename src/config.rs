pub mod pages;

use std::{error::Error, fs, io, path::PathBuf};

use axial_core::{Decorations, KeyboardConfig, Options, Reload, WindowManager};
use axial_ui::pages::{Ime, McpDefaults};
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
    gpu: Option<PathBuf>,
    outputs: Vec<axial_core::OutputConfig>,
    rotations: std::collections::BTreeMap<String, u16>,
    decorations: Decorations,
    pub physical_seats: Vec<axial_core::PhysicalSeat>,
    pub keyboard: KeyboardConfig,
    ime: Ime,
    terminal: Vec<String>,
    shell: Vec<String>,
    shell_helpers: Vec<PathBuf>,
    clipboard_helpers: Vec<PathBuf>,
    single_seat_apps: Vec<PathBuf>,
    theme: Theme,
    accent: Option<[f64; 3]>,
    unfocused_border_color: Option<[f64; 3]>,
    window_corner_radius: u8,
    pub capture: bool,
    mcp: bool,
    mcp_defaults: McpDefaults,
    xwayland: bool,
    rd_server: Option<std::net::IpAddr>,
    preallocated_seats: usize,
    pub thumbnail_fps: Option<u8>,
    pub grid: [u32; 2],
    initial_size: [Length; 2],
    initial_position: axial_wm::InitialPosition,
    pub shortcuts: Shortcuts,
    animation: AnimationConfig,
    shaders: ShaderConfig,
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
            unfocused_border_color: Some(axial_wm::DEFAULT_UNFOCUSED_BORDER_COLOR),
            window_corner_radius: axial_wm::DEFAULT_CORNER_RADIUS,
            capture: true,
            mcp: true,
            mcp_defaults: McpDefaults::default(),
            xwayland: false,
            rd_server: None,
            gpu: None,
            outputs: Vec::new(),
            rotations: Default::default(),
            preallocated_seats: 1,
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
            Err(e) if !required && e.kind() == io::ErrorKind::NotFound => Ok((
                Self::default(),
                format!("built-in defaults, {label} not found"),
            )),
            Err(e) => Err(format!("{label}: {e}").into()),
        }
    }

    pub fn prepare(
        &self,
        mut next: Self,
        wm: &AxialWm,
    ) -> Result<(Self, AxialWm, Reload), Box<dyn Error>> {
        // Validate the complete candidate before keeping the live subset.
        let mut options = Options::default();
        let candidate = next.clone().apply(&mut options)?;
        next.keyboard.check_keymap()?;
        let mut restart = Vec::new();
        let mut changed = Vec::new();
        macro_rules! startup {
            ($($key:ident),+) => {$(
                if self.$key != next.$key {
                    restart.push(stringify!($key));
                    next.$key = self.$key.clone();
                }
            )+};
        }
        startup!(
            decorations,
            ime,
            shell,
            shell_helpers,
            clipboard_helpers,
            rotations,
            gpu,
            outputs,
            grid,
            physical_seats,
            preallocated_seats,
            xwayland,
            capture
        );
        if !self.capture {
            // The shared capture sockets are created at session startup.
            startup!(mcp, rd_server);
        }
        macro_rules! live {
            ($($key:ident),+) => {$(
                if self.$key != next.$key {
                    changed.push(stringify!($key));
                }
            )+};
        }
        live!(
            single_seat_apps,
            theme,
            accent,
            unfocused_border_color,
            window_corner_radius,
            shortcuts,
            terminal,
            initial_size,
            initial_position,
            animation,
            thumbnail_fps,
            mcp,
            rd_server,
            keyboard
        );
        if next.shaders != self.shaders || candidate.shaders() != wm.shaders() {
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

    fn validate_colors(&self) -> Result<(), Box<dyn Error>> {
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

    pub fn apply(self, options: &mut Options) -> Result<AxialWm, Box<dyn Error>> {
        self.validate_colors()?;
        self.mcp_defaults.validate()?;
        axial_core::validate_physical_seats(&self.physical_seats)?;
        options.physical_seats = self.physical_seats;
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
            (
                "single_seat_apps",
                self.single_seat_apps,
                &mut options.single_seat_apps,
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
        if let Some(node) = self.gpu {
            if !node.is_absolute() {
                return Err("gpu requires an absolute DRM node path".into());
            }
            options.gpu.get_or_insert(node);
        }
        let mut names = std::collections::HashSet::new();
        for output in &self.outputs {
            if output.connector.is_empty() || output.connector.contains(char::is_whitespace) {
                return Err("outputs requires a connector name such as card1-DP-1".into());
            }
            if !names.insert(&output.connector) {
                return Err(format!("duplicate output connector {}", output.connector).into());
            }
        }
        // A CLI layout replaces the entire saved selection, including its secondary ports.
        if options.headless.is_none() && options.auto_outputs() {
            let mut outputs = self.outputs.into_iter();
            options.output = outputs.next();
            options.secondary = outputs.collect();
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
        options.mcp = self.capture && self.mcp;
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
            self.initial_position,
            self.terminal,
            self.animation,
            self.shaders,
        )?;
        wm.set_theme(
            self.theme == Theme::Relative,
            self.accent,
            self.unfocused_border_color,
            self.window_corner_radius,
        );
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
    fn reload_preserves_pending_changes_until_reverted() {
        let initial = Config::default();
        let wm = initial
            .clone()
            .apply(&mut Options::default())
            .expect("valid defaults");
        let mut next = initial.clone();
        next.grid = [24, 24];
        next.physical_seats[0].name = "Local".into();
        next.terminal = vec!["foot".into()];
        let (active, wm, report) = initial.prepare(next.clone(), &wm).expect("partial update");
        assert_eq!(report.changed, ["terminal"]);
        assert_eq!(report.restart, ["grid", "physical_seats"]);
        assert_eq!(active.grid, initial.grid);
        assert_eq!(active.physical_seats, initial.physical_seats);
        let (_, _, report) = active.prepare(next.clone(), &wm).expect("resave");
        assert_eq!(report.restart, ["grid", "physical_seats"]);
        assert!(report.changed.is_empty());
        next.grid = [0, 24];
        next.terminal = vec!["other".into()];
        assert!(active.prepare(next, &wm).is_err());
        let (_, _, report) = active.prepare(initial, &wm).expect("revert");
        assert!(report.restart.is_empty());
        assert_eq!(report.changed, ["terminal"]);
    }

    #[test]
    fn cli_layout_and_headless_ignore_configured_connectors() {
        let cfg: Config =
            serde_saphyr::from_str("outputs: [{connector: eDP-1}, {connector: DP-1, hz: 60}]")
                .expect("valid displays");
        for mut options in [
            Options {
                headless: Some([1920, 1080]),
                ..Default::default()
            },
            Options {
                hz: Some(30),
                ..Default::default()
            },
        ] {
            cfg.clone().apply(&mut options).expect("apply");
            assert!(options.output.is_none() && options.secondary.is_empty());
        }
    }

    #[test]
    fn invalid_settings_never_silently_revert_to_defaults() {
        for text in [
            "shortcuts: {teminal: Mod+Enter}",
            "ime: fcitx5\nime: ibus",
            "keyboard: {repeat_rate: -1}",
            "physical_seats: []",
            "physical_seats: [{name: Desk}, {name: Desk}]",
            "physical_seats: [{name: reserved-1}]",
            "physical_seats: [{name: Desk}, {name: Guest, devices: [/dev/input/event5]}]",
            "physical_seats: [{name: Desk}, {name: A, devices: [/dev/input/by-path/test-event-kbd]}, {name: B, devices: [/dev/input/by-path/test-event-kbd]}]",
            "grid: [0, 32]",
            "outputs: [{connector: ''}]",
            "outputs: [{connector: DP-1, hz: 0}]",
            "outputs: [{connector: DP-1}, {connector: DP-1}]",
            "outputs: [{connector: DP-1, origin: [0]}]",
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
