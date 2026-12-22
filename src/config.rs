pub mod pages;

use axial_wm::config::Config;
use std::{error::Error, fs, io, path::PathBuf};

pub const EXAMPLE: &str = include_str!("../config.yaml");

pub fn user_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("axial/config.yaml"))
}

fn resolve_shaders(config: &mut Config, path: &std::path::Path) {
    let parent = path.parent().expect("configuration file has a parent");
    let shaders = &mut config.shaders;
    for file in [
        &mut shaders.window_border,
        &mut shaders.viewport_border,
        &mut shaders.grid,
    ]
    .into_iter()
    .flatten()
    {
        *file = parent.join(&*file);
    }
}

pub fn load(
    path: Option<&std::path::Path>,
    required: bool,
) -> Result<(Config, String), Box<dyn Error>> {
    let Some(path) = path else {
        return Ok((Config::default(), "built-in defaults".into()));
    };
    let label = path.display().to_string();
    match fs::read_to_string(path) {
        Ok(text) => {
            let mut config: Config =
                serde_saphyr::from_str(&text).map_err(|e| format!("{label}: {e}"))?;
            resolve_shaders(&mut config, path);
            Ok((config, label))
        }
        Err(e) if !required && e.kind() == io::ErrorKind::NotFound => Ok((
            Config::default(),
            format!("built-in defaults, {label} not found"),
        )),
        Err(e) => Err(format!("{label}: {e}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_core::Options;
    use axial_wm::Length;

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
        let mut wm = axial_wm::AxialWm::new(
            initial
                .apply(&mut Options::default())
                .expect("valid defaults"),
        );
        let mut next = initial.clone();
        next.grid = [24, 24];
        next.terminal = vec!["foot".into()];
        let (active, policy, report) = initial.prepare(next.clone(), &wm).expect("partial update");
        wm.reconfigure(policy);
        assert_eq!(report.changed, ["terminal"]);
        assert_eq!(report.restart, ["grid"]);
        assert_eq!(active.grid, initial.grid);
        let (_, _, report) = active.prepare(next.clone(), &wm).expect("resave");
        assert_eq!(report.restart, ["grid"]);
        assert!(report.changed.is_empty());
        next.grid = [0, 24];
        next.terminal = vec!["other".into()];
        assert!(active.prepare(next, &wm).is_err());
        let (_, _, report) = active.prepare(initial, &wm).expect("revert");
        assert!(report.restart.is_empty());
        assert_eq!(report.changed, ["terminal"]);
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
