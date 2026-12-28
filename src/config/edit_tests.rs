use super::*;
use axial_config::EXAMPLE;
use std::path::Path;

fn update(path: &Path, change: Option<(Config, Config)>) -> Result<Config, Box<dyn Error>> {
    axial_config::edit::update(
        |file| {
            let (config, _) = Config::load(Some(file), true)?;
            crate::check_keymap(&config.keyboard)?;
            apply(config, &mut Options::default())?;
            Ok(())
        },
        path,
        change,
    )
}

#[test]
fn editing_the_example_keeps_comments_and_rejects_stale_writes() {
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("config.yaml");
    fs::write(&path, EXAMPLE).expect("default config");
    let old = update(&path, None).expect("read");
    let new = Config {
        mcp: false,
        rd_server: Some("127.0.0.1".parse().expect("loopback")),
        theme: Theme::Relative,
        accent: Some([0.5, 0.25, 1.]),
        unfocused_border_color: Some([0.2, 0.3, 0.4]),
        window_corner_radius: 0,
        animation: axial_config::AnimationConfig {
            easing: [0.2, -0.2, 0.9, 1.1],
            grid_opacity: 0.15,
            mod_zoom: 0.75,
            duration_ms: 320,
        },
        initial_size: [axial_config::Length::Full; 2],
        initial_position: axial_config::InitialPosition::Avoid,
        keyboard: axial_config::KeyboardConfig {
            repeat_delay_ms: 450,
            repeat_rate: 32,
            layout: "us".into(),
            model: "pc105".into(),
            ..old.keyboard.clone()
        },
        shortcuts: axial_config::Shortcuts {
            close: "Mod+X".into(),
            wmc: std::collections::BTreeMap::from([("Mod+M".into(), "move ".into())]),
            ..old.shortcuts.clone()
        },
        terminal: vec!["foot".into(), "--title=some title".into()],
        single_seat_apps: vec![std::env::current_exe().expect("test executable")],
        client_scheduling: axial_config::ClientScheduling::Hybrid,
        frame_margin_us: 175.try_into().expect("positive margin"),
        client_sync: serde_saphyr::from_str("org.example.Player: {sync_period_us: 33333}")
            .expect("app rule"),
        thumbnail_fps: Some(10),
        ..old.clone()
    };
    update(&path, Some((old.clone(), new.clone()))).expect("edit");
    let saved = fs::read_to_string(&path).expect("saved config");
    assert!(saved.contains("# relative follows the XDG Settings portal"));
    assert!(saved.contains("# Move, zoom, resize and visibility transitions"));
    let wm = apply(old.clone(), &mut Options::default()).expect("WM");
    let (written, _) = Config::load(Some(&path), true).expect("edited YAML");
    let (live, _, report) = prepare(&old, written.clone(), &wm.shaders, true).expect("hot reload");
    assert!(report.restart.is_empty());
    assert_eq!(live, written);
    for key in [
        "theme",
        "accent",
        "unfocused_border_color",
        "window_corner_radius",
        "initial_size",
        "initial_position",
        "animation",
        "client_scheduling",
        "client_sync",
        "frame_margin_us",
        "thumbnail_fps",
        "mcp",
        "rd_server",
        "keyboard",
        "terminal",
        "single_seat_apps",
        "shortcuts",
    ] {
        assert!(report.changed.contains(&key), "missing live setting {key}");
    }
    assert!(update(&path, Some((old.clone(), old.clone()))).is_err());
    assert_eq!(update(&path, None).expect("reread"), new);
    update(&path, Some((new, old.clone()))).expect("reset");
    assert_eq!(update(&path, None).expect("reset config"), old);
}

#[test]
fn session_and_mcp_edits_preserve_the_example_and_reset_cleanly() {
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("config.yaml");
    fs::write(&path, EXAMPLE).expect("example");
    let old = update(&path, None).expect("read");
    let new = Config {
        rotations: std::collections::BTreeMap::from([("DP-2".into(), 270)]),
        subpixel: std::collections::BTreeMap::from([(
            "DP-2".into(),
            axial_config::display::Subpixel::Bgr,
        )]),
        grid: [64, 72],
        ime: axial_config::Ime::Ibus,
        shell: vec!["dms".into(), "run".into()],
        shell_helpers: vec![std::env::current_exe().expect("test executable")],
        clipboard_helpers: vec![std::env::current_exe().expect("test executable")],
        xwayland: true,
        decorations: axial_config::Decorations::Client,
        physical_seats: vec![
            axial_config::PhysicalSeat {
                name: "Desk".into(),
                devices: vec![],
            },
            axial_config::PhysicalSeat {
                name: "Guest".into(),
                devices: vec![
                    "/dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd".into(),
                    "/dev/input/by-path/pci-0000:00:14.0-usb-0:3:1.0-event-mouse".into(),
                ],
            },
        ],
        preallocated_seats: 2,
        capture: false,
        mcp_defaults: axial_config::McpDefaults {
            cursor_duration_ms: 200,
            idle_timeout_secs: 600,
        },
        ..old.clone()
    };
    update(&path, Some((old.clone(), new.clone()))).expect("edit");
    assert_eq!(update(&path, None).expect("reread"), new);
    let saved = fs::read_to_string(&path).expect("saved config");
    assert!(saved.contains("# Pointer moves only"));
    update(&path, Some((new, old.clone()))).expect("restore");
    assert_eq!(update(&path, None).expect("restored"), old);
}

#[test]
fn gpu_override_is_restart_only_and_automatic_removes_it() {
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("config.yaml");
    fs::write(&path, EXAMPLE).expect("default config");
    let auto = update(&path, None).expect("read");
    let manual = Config {
        gpu: Some("/dev/dri/by-path/pci-0000:00:02.0-render".into()),
        ..auto.clone()
    };
    update(&path, Some((auto.clone(), manual.clone()))).expect("pin");
    assert_eq!(update(&path, None).expect("read pin"), manual);
    let (saved, _) = Config::load(Some(&path), true).expect("saved");
    let wm = apply(Config::default(), &mut Options::default()).expect("WM");
    let (live, _, report) = prepare(&Config::default(), saved, &wm.shaders, true).expect("reload");
    assert_eq!(report.restart, ["gpu"]);
    assert_eq!(live.gpu, None);
    update(&path, Some((manual, auto))).expect("automatic");
    let saved = fs::read_to_string(&path).expect("saved");
    assert!(!saved.lines().any(|line| line.starts_with("gpu:")));
    assert!(saved.contains("# gpu: /dev/dri/by-path/"));
}

#[test]
fn display_selection_round_trips_and_waits_for_restart() {
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("config.yaml");
    fs::write(&path, EXAMPLE).expect("default config");
    let auto = update(&path, None).expect("load automatic config");
    let mut fixed = auto.clone();
    fixed.outputs = serde_saphyr::from_str(
        "- { connector: card1-DP-1 }\n- { connector: card2-DP-1, hz: 60, origin: [-1920, 0], sync: false, sync_priority: -1, sync_period_us: 20000 }",
    )
    .expect("mixed-card layout");
    update(&path, Some((auto.clone(), fixed.clone()))).expect("save outputs");
    let (saved, _) = Config::load(Some(&path), true).expect("saved");
    let mut session = Options::default();
    let wm = apply(saved.clone(), &mut session).expect("startup");
    assert_eq!(session.output.as_ref(), fixed.outputs.first());
    assert_eq!(session.secondary, fixed.outputs[1..]);
    let (active, _, report) =
        prepare(&Config::default(), saved, &wm.shaders, true).expect("reload");
    assert!(active.outputs.is_empty());
    assert_eq!(report.restart, ["outputs"]);
    let mut reordered = fixed.clone();
    reordered.outputs.reverse();
    let mut pending = reordered.clone();
    pending.outputs[0].sync = true;
    let (active, _, report) = prepare(&fixed, pending, &wm.shaders, true).expect("live sync");
    assert_eq!(report.restart, ["outputs"]);
    assert_eq!(report.changed, ["outputs.sync"]);
    assert!(active.outputs[1].sync);
    assert_eq!(
        report.scheduling.outputs[1]
            .sync_period_us
            .map(|us| us.get()),
        Some(20000)
    );
    update(&path, Some((fixed, reordered.clone()))).expect("change primary");
    assert_eq!(update(&path, None).expect("reread"), reordered);
    update(&path, Some((reordered, auto.clone()))).expect("restore automatic");
    assert_eq!(update(&path, None).expect("reread"), auto);
    assert!(
        fs::read_to_string(&path)
            .expect("config")
            .contains("# Initial clockwise rotation")
    );
}

#[test]
fn invalid_edits_never_replace_the_file() {
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("config.yaml");
    let source = "theme: fixed # original\n";
    fs::write(&path, source).expect("write settings");
    let old = update(&path, None).expect("read settings");
    let mut next = old.clone();
    next.single_seat_apps.push(path.clone());
    assert!(update(&path, Some((old.clone(), next))).is_err());
    assert_eq!(fs::read_to_string(&path).expect("unchanged file"), source);
    let mut next = old.clone();
    next.unfocused_border_color = Some([0.0, 1.1, 1.0]);
    assert!(update(&path, Some((old.clone(), next))).is_err());
    assert_eq!(fs::read_to_string(&path).expect("unchanged file"), source);
    let mut next = old.clone();
    next.shortcuts.terminal = next.shortcuts.close.clone();
    assert!(update(&path, Some((old.clone(), next))).is_err());
    assert_eq!(fs::read_to_string(&path).expect("unchanged file"), source);
    let mut next = old.clone();
    next.shaders.grid = Some("missing.slang".into());
    assert!(update(&path, Some((old, next))).is_err());
    assert_eq!(fs::read_to_string(&path).expect("unchanged file"), source);
}

#[test]
fn application_edits_preserve_arguments_media_overrides_and_palette_spaces() {
    use axial_config::{KeyAction, Media};
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("config.yaml");
    fs::write(&path, EXAMPLE).expect("example");
    let before = update(&path, None).expect("read");
    let mut next = before.clone();
    next.shortcuts.commands.remove("Mod+Enter");
    next.shortcuts.commands.insert(
        "Mod+E".into(),
        Some(KeyAction::Launch(vec![
            "demo".into(),
            "two words".into(),
            "#42".into(),
            String::new(),
        ])),
    );
    next.shortcuts
        .commands
        .insert("F13".into(), Some(KeyAction::Media(Media::PlayPause)));
    next.shortcuts.commands.insert("MicMute".into(), None);
    next.shortcuts.wmc.insert("Mod+R".into(), "resize ".into());
    update(&path, Some((before, next.clone()))).expect("apply commands");
    assert_eq!(update(&path, None).expect("reload"), next);
}

#[test]
fn reload_detects_shader_changes_at_the_same_path() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("border.slang");
    let mut config = Config::default();
    config.shaders.window_border = Some(file.clone());
    fs::write(&file, include_str!("../../examples/shaders/focus.slang"))?;
    let initial = apply(config.clone(), &mut Options::default())?;

    fs::write(&file, include_str!("../../examples/shaders/viewport.slang"))?;
    let (_, updated, report) = prepare(&config, config.clone(), &initial.shaders, true)?;
    assert_eq!(report.changed, ["shaders"]);
    let (_, _, report) = prepare(&config, config.clone(), &updated.shaders, true)?;
    assert!(report.changed.is_empty());
    Ok(())
}

#[test]
fn writes_relative_shader_paths_and_complex_shortcuts() {
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("config.yaml");
    let file = "focus.slang";
    fs::write(
        dir.path().join(file),
        include_str!("../../examples/shaders/focus.slang"),
    )
    .expect("shader file");
    fs::write(
        dir.path().join("viewport.slang"),
        include_str!("../../examples/shaders/viewport.slang"),
    )
    .expect("viewport shader");
    fs::write(
        dir.path().join("grid.slang"),
        include_str!("../../examples/shaders/grid.slang"),
    )
    .expect("grid shader");
    let old = update(&path, None).expect("defaults");
    let mut new = old.clone();
    new.shaders.window_border = Some(file.into());
    new.shaders.viewport_border = Some("viewport.slang".into());
    new.shaders.grid = Some("grid.slang".into());
    new.shortcuts.commands.insert("Calc".into(), None);
    new.shortcuts.screenshot_editor = vec!["my-editor".into(), "--file".into(), "-".into()];
    new.accent = Some([33. / 255., 137. / 255., 227. / 255.]);
    new.unfocused_border_color = None;
    update(&path, Some((old.clone(), new.clone()))).expect("save");
    assert_eq!(update(&path, None).expect("reload"), new);
    update(&path, Some((new, old.clone()))).expect("restore defaults");
    assert_eq!(update(&path, None).expect("reread"), old);
}

#[test]
fn saving_without_a_file_adds_only_overrides() {
    let dir = tempfile::tempdir().expect("config directory");
    let path = dir.path().join("sub/config.yaml");
    let old = update(&path, None).expect("defaults");
    let new = Config {
        animation: axial_config::AnimationConfig {
            easing: [0., 0., 1., 1.],
            ..old.animation
        },
        keyboard: axial_config::KeyboardConfig {
            repeat_rate: 0,
            ..old.keyboard.clone()
        },
        ..old.clone()
    };
    update(&path, Some((old.clone(), new.clone()))).expect("write");
    assert_eq!(update(&path, None).expect("read"), new);
    assert!(
        !fs::read_to_string(&path)
            .expect("new config")
            .contains("theme:")
    );
}
