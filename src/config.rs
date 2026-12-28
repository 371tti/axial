use axial_config::{Config, Ime, Theme};
use axial_core::{Options, Reload, WindowManager};
use axial_wm::AxialWm;
use std::{error::Error, fs, time::Duration};

#[cfg(test)]
mod edit_tests;

pub fn prepare(
    current: &Config,
    mut next: Config,
    wm: &AxialWm,
) -> Result<(Config, AxialWm, Reload), Box<dyn Error>> {
    // Validate the complete candidate before keeping the live subset.
    let mut options = Options::default();
    let candidate = apply(next.clone(), &mut options)?;
    axial_core::check_keymap(&next.keyboard)?;
    let mut restart = Vec::new();
    let mut changed = Vec::new();
    macro_rules! startup {
        ($($key:ident),+) => {$(
            if current.$key != next.$key {
                restart.push(stringify!($key));
                next.$key = current.$key.clone();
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
        subpixel,
        gpu,
        grid,
        preallocated_seats,
        xwayland,
        capture
    );
    // Follow connectors across pending layout changes, including reordering.
    let mut active = current.outputs.clone();
    for output in &mut active {
        if let Some(saved) = next
            .outputs
            .iter()
            .find(|o| o.connector == output.connector)
        {
            output.sync = saved.sync;
            output.sync_priority = saved.sync_priority;
            output.sync_period_us = saved.sync_period_us;
        }
    }
    if active != current.outputs {
        changed.push("outputs.sync");
    }
    if active != next.outputs {
        restart.push("outputs");
        next.outputs = active;
    }
    if !current.capture {
        // The shared capture sockets are created at session startup.
        startup!(mcp, rd_server);
    }
    macro_rules! live {
        ($($key:ident),+) => {$(
            if current.$key != next.$key {
                changed.push(stringify!($key));
            }
        )+};
    }
    live!(
        physical_seats,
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
        client_sync,
        frame_margin_us,
        thumbnail_fps,
        mcp,
        rd_server,
        keyboard
    );
    if next.shaders != current.shaders || candidate.shaders() != wm.shaders() {
        changed.push("shaders");
    }
    let report = Reload {
        single_seat_apps: options.single_seat_apps,
        changed,
        restart,
        warning: None,
        outputs: next.outputs.clone(),
        client_sync: options.client_sync,
        frame_margin: options.frame_margin,
        thumbnail_fps: next.thumbnail_fps,
        mcp: next.capture && next.mcp,
        rd_server: next.rd_server,
    };
    Ok((next, candidate, report))
}

pub fn apply(config: Config, options: &mut Options) -> Result<AxialWm, Box<dyn Error>> {
    config.validate_colors()?;
    config.mcp_defaults.validate()?;
    axial_config::validate_physical_seats(&config.physical_seats)?;
    options.physical_seats = config.physical_seats;
    if config.shell.first().is_some_and(|s| s.trim().is_empty())
        || config.shell.iter().any(|s| s.contains('\0'))
    {
        return Err("shell needs an executable followed by optional arguments".into());
    }
    if config.shell.is_empty() && !config.shell_helpers.is_empty() {
        return Err("shell_helpers requires a shell command".into());
    }
    for (name, paths, files) in [
        (
            "shell_helpers",
            config.shell_helpers,
            &mut options.shell_helpers,
        ),
        (
            "clipboard_helpers",
            config.clipboard_helpers,
            &mut options.clipboard_helpers,
        ),
        (
            "single_seat_apps",
            config.single_seat_apps,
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
    if let Some(node) = config.gpu {
        if !node.is_absolute() {
            return Err("gpu requires an absolute DRM node path".into());
        }
        options.gpu.get_or_insert(node);
    }
    let mut names = std::collections::HashSet::new();
    for output in &config.outputs {
        if !names.insert(&output.connector) {
            return Err(format!("duplicate output connector {}", output.connector).into());
        }
    }
    for name in names.into_iter().chain(config.subpixel.keys()) {
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err("expected a connector name such as card1-DP-1".into());
        }
    }
    for (name, order) in config.subpixel {
        use axial_config::display::Subpixel::*;
        use axial_core::Subpixel;
        let order = match order {
            Rgb => Subpixel::HorizontalRgb,
            Bgr => Subpixel::HorizontalBgr,
            Vrgb => Subpixel::VerticalRgb,
            Vbgr => Subpixel::VerticalBgr,
            None => Subpixel::None,
        };
        options.subpixel.insert(name, order);
    }
    // A CLI layout replaces the entire saved selection, including its secondary ports.
    if options.headless.is_none() && options.auto_outputs() {
        options.configured_outputs = !config.outputs.is_empty();
        let mut outputs = config.outputs.into_iter();
        options.output = outputs.next();
        options.secondary = outputs.collect();
    }
    for (name, degrees) in config.rotations {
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
    if config.rd_server.is_some() && !config.capture {
        return Err("rd_server requires capture: true".into());
    }
    options.capture = config.capture;
    options.mcp = config.capture && config.mcp;
    options.xwayland = config.xwayland;
    options.rd_server = config.rd_server;
    if config.client_sync.keys().any(String::is_empty) {
        return Err("client_sync requires a nonempty app ID or X11 class".into());
    }
    options.client_sync = config.client_sync;
    options.frame_margin = Duration::from_micros(config.frame_margin_us.get().into());
    options.thumbnail_fps = config.thumbnail_fps;
    options.preallocated_seats = config.preallocated_seats;
    options.shell = config.shell.into_iter().map(Into::into).collect();
    options.decorations = config.decorations;
    options.keyboard = config.keyboard;
    options.im_module = match config.ime {
        Ime::Fcitx5 => Some("fcitx".into()),
        Ime::Ibus => Some("ibus".into()),
        Ime::Inherit => None,
    };
    let mut wm = AxialWm::new(
        config.shortcuts,
        config.grid,
        config.initial_size,
        config.initial_position,
        config.terminal,
        config.animation,
        config.shaders,
    )?;
    wm.set_theme(
        config.theme == Theme::Relative,
        config.accent,
        config.unfocused_border_color,
        config.window_corner_radius,
    );
    Ok(wm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_config::{EXAMPLE, Length};

    #[test]
    fn printed_configuration_matches_the_built_in_defaults() {
        let example: Config =
            serde_saphyr::from_str(EXAMPLE).expect("bundled configuration must parse");
        assert_eq!(example, Config::default());
        let mut options = Options::default();
        apply(example, &mut options).expect("default configuration must apply");
        assert_eq!(options.im_module.as_deref(), Some("fcitx".as_ref()));
        axial_core::check_keymap(&options.keyboard).expect("valid default keymap");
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
        apply(config, &mut options).expect("partial configuration must apply");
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
        let wm = apply(initial.clone(), &mut Options::default()).expect("valid defaults");
        let mut next = initial.clone();
        next.grid = [24, 24];
        next.physical_seats[0].name = "Local".into();
        next.terminal = vec!["foot".into()];
        let (active, wm, report) = prepare(&initial, next.clone(), &wm).expect("partial update");
        assert_eq!(report.changed, ["physical_seats", "terminal"]);
        assert_eq!(report.restart, ["grid"]);
        assert_eq!(active.grid, initial.grid);
        assert_eq!(active.physical_seats, next.physical_seats);
        let (_, _, report) = prepare(&active, next.clone(), &wm).expect("resave");
        assert_eq!(report.restart, ["grid"]);
        assert!(report.changed.is_empty());
        next.grid = [0, 24];
        next.terminal = vec!["other".into()];
        assert!(prepare(&active, next, &wm).is_err());
        let (_, _, report) = prepare(&active, initial, &wm).expect("revert");
        assert!(report.restart.is_empty());
        assert_eq!(report.changed, ["physical_seats", "terminal"]);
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
            apply(cfg.clone(), &mut options).expect("apply");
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
            "physical_seats: [{name: Desk}, {name: A, devices: [/dev/input/by-path/test-event-kbd, /dev/input/by-path/test-event-kbd]}]",
            "grid: [0, 32]",
            "outputs: [{connector: ''}]",
            "client_sync: {'': {sync: false}}",
            "client_sync: {org.example.Player: {sync_period_us: 0}}",
            "frame_margin_us: 0",
            "frame_margin_us: -1",
            "outputs: [{connector: DP-1, sync: false, sync_period_us: 0}]",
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
                    apply(config, &mut options).is_err()
                        || axial_core::check_keymap(&options.keyboard).is_err(),
                    "accepted {text}",
                );
            }
        }
    }
}
