use super::{Config, Theme, user_path};
use axial_core::Options;
use axial_ui::pages::{self, Page, Preferences};
use std::{
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use yaml_edit::{Document, Mapping, Sequence, path::YamlPath};

pub fn open(page: Page, path: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    let path = path.or_else(user_path).ok_or("Cannot locate config.yaml")?;
    pages::run(
        page,
        std::path::absolute(&path)?,
        preferences(&Config::default()),
        move |change| update(&path, change).map_err(|e| e.to_string()),
    )
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

fn section(doc: &Document, name: &str, edit: impl FnOnce(&Mapping)) {
    if let Some(mapping) = doc.get_mapping(name) {
        edit(&mapping);
    } else {
        let mapping = Mapping::new();
        edit(&mapping);
        doc.set(name, mapping);
    }
}

fn preferences(cfg: &Config) -> Preferences {
    Preferences {
        gpu: cfg.gpu.clone(),
        outputs: cfg.outputs.clone(),
        capture: cfg.capture,
        mcp: cfg.mcp,
        rd_server: cfg.rd_server,
        relative: cfg.theme == Theme::Relative,
        accent: cfg.accent,
        unfocused_border_color: cfg.unfocused_border_color,
        window_corner_radius: cfg.window_corner_radius,
        animation: cfg.animation,
        initial_size: cfg.initial_size,
        initial_position: cfg.initial_position,
        thumbnail_fps: cfg.thumbnail_fps,
        keyboard: cfg.keyboard.clone(),
        terminal: cfg.terminal.clone(),
        single_seat_apps: cfg.single_seat_apps.clone(),
        shortcuts: cfg.shortcuts.clone(),
        shaders: cfg.shaders.clone(),
    }
}

// Use the config types' own field names. Only replace changed leaves, keeping
// comments and the original style of untouched sections and command maps.
fn write_section<T: serde::Serialize>(
    doc: &Document,
    name: &str,
    old: &T,
    new: &T,
) -> Result<(), Box<dyn Error>> {
    let old = serde_json::to_value(old)?;
    let new = serde_json::to_value(new)?;
    for (key, value) in new.as_object().expect("named configuration fields") {
        if old[key] != *value {
            let item: Document = format!("value: {value}\n").parse()?;
            doc.try_set_path(
                &format!("{name}.{key}"),
                item.get("value").ok_or("Invalid YAML value")?,
            )?;
        }
    }
    Ok(())
}

fn update(
    path: &Path,
    change: Option<(Preferences, Preferences)>,
) -> Result<Preferences, Box<dyn Error>> {
    let source = read(path)?;
    let mut cfg: Config = if source.is_empty() {
        Config::default()
    } else {
        serde_saphyr::from_str(&source)?
    };
    cfg.validate_colors()?;
    cfg.animation.validate()?;
    let current = preferences(&cfg);
    let Some((original, next)) = change else {
        return Ok(current);
    };
    if original != current {
        return Err("Settings changed on disk. Reload before saving.".into());
    }
    if current == next {
        return Ok(current);
    }
    let doc = if source.is_empty() {
        Document::new_mapping()
    } else {
        source.parse()?
    };
    if current.gpu != next.gpu {
        cfg.gpu.clone_from(&next.gpu);
        if let Some(path) = &next.gpu {
            doc.set("gpu", path.to_str().ok_or("GPU path must be UTF-8")?);
        } else {
            doc.remove("gpu");
        }
    }
    if current.outputs != next.outputs {
        cfg.outputs.clone_from(&next.outputs);
        let outputs = if next.outputs.is_empty() {
            Sequence::new_flow()
        } else {
            Sequence::new()
        };
        for output in &next.outputs {
            let row = Mapping::new_flow();
            row.set("connector", output.connector.as_str());
            if let Some(hz) = output.hz {
                row.set("hz", hz.get());
            }
            if let Some([x, y]) = output.origin {
                let xy = Sequence::new_flow();
                xy.push(x);
                xy.push(y);
                row.set("origin", xy);
            }
            outputs.push(row);
        }
        doc.set("outputs", outputs);
    }
    if current.mcp != next.mcp {
        cfg.mcp = next.mcp;
        doc.set("mcp", next.mcp);
    }
    if current.rd_server != next.rd_server {
        cfg.rd_server = next.rd_server;
        doc.set("rd_server", next.rd_server.map(|addr| addr.to_string()));
    }
    if current.relative != next.relative {
        cfg.theme = if next.relative {
            Theme::Relative
        } else {
            Theme::Fixed
        };
        doc.set("theme", if next.relative { "relative" } else { "fixed" });
    }
    let color = |rgb: [f64; 3]| {
        let values = Sequence::new_flow();
        for channel in rgb {
            values.push(channel);
        }
        values
    };
    if current.accent != next.accent {
        cfg.accent = next.accent;
        if let Some(rgb) = next.accent {
            doc.set("accent", color(rgb));
        } else {
            doc.remove("accent");
        }
    }
    if current.unfocused_border_color != next.unfocused_border_color {
        cfg.unfocused_border_color = next.unfocused_border_color;
        doc.set(
            "unfocused_border_color",
            next.unfocused_border_color.map(color),
        );
    }
    if current.window_corner_radius != next.window_corner_radius {
        cfg.window_corner_radius = next.window_corner_radius;
        doc.set("window_corner_radius", next.window_corner_radius);
    }
    if current.animation != next.animation {
        let old = current.animation;
        let new = next.animation;
        cfg.animation = new;
        section(&doc, "animation", |map| {
            if old.easing != new.easing {
                let easing = Sequence::new_flow();
                for value in new.easing {
                    easing.push(value);
                }
                map.set("easing", easing);
            }
            if old.duration_ms != new.duration_ms {
                map.set("duration_ms", new.duration_ms);
            }
            if old.mod_zoom != new.mod_zoom {
                map.set("mod_zoom", new.mod_zoom);
            }
            if old.grid_opacity != new.grid_opacity {
                map.set("grid_opacity", new.grid_opacity);
            }
        });
    }
    if current.initial_size != next.initial_size {
        cfg.initial_size = next.initial_size;
        let size = Sequence::new_flow();
        for length in next.initial_size {
            size.push(length.to_string());
        }
        doc.set("initial_size", size);
    }
    if current.initial_position != next.initial_position {
        cfg.initial_position = next.initial_position;
        doc.set(
            "initial_position",
            serde_json::to_value(next.initial_position)?
                .as_str()
                .expect("position is a named option"),
        );
    }
    if current.thumbnail_fps != next.thumbnail_fps {
        cfg.thumbnail_fps = next.thumbnail_fps;
        doc.set("thumbnail_fps", next.thumbnail_fps);
    }
    let strings = |name: &str, items: &[String]| {
        let values = Sequence::new_flow();
        for item in items {
            values.push(item.as_str());
        }
        doc.set(name, values);
    };
    if current.terminal != next.terminal {
        strings("terminal", &next.terminal);
        cfg.terminal.clone_from(&next.terminal);
    }
    if current.single_seat_apps != next.single_seat_apps {
        let paths = next
            .single_seat_apps
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>();
        strings("single_seat_apps", &paths);
        cfg.single_seat_apps.clone_from(&next.single_seat_apps);
    }
    macro_rules! section {
        ($field:ident) => {
            if current.$field != next.$field {
                write_section(&doc, stringify!($field), &current.$field, &next.$field)?;
                cfg.$field = next.$field.clone();
            }
        };
    }
    section!(keyboard);
    section!(shortcuts);
    section!(shaders);
    let output = doc.to_string();
    // Never replace a hand-written file if the lossless edit changed other settings.
    if serde_saphyr::from_str::<Config>(&output)? != cfg {
        return Err("Cannot safely update this YAML layout. Edit config.yaml directly.".into());
    }
    let path = if path.is_symlink() {
        path.canonicalize()?
    } else {
        std::path::absolute(path)?
    };
    let parent = path.parent().ok_or("Invalid configuration path")?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(output.as_bytes())?;
    let (candidate, _) = Config::load(Some(temp.path()), true)?;
    candidate.keyboard.check_keymap()?;
    candidate.apply(&mut Options::default())?;
    if read(&path)? != source {
        return Err("Configuration changed on disk. Reload before saving.".into());
    }
    temp.persist(path)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_the_example_keeps_comments_and_rejects_stale_writes() {
        let dir = tempfile::tempdir().expect("config directory");
        let path = dir.path().join("config.yaml");
        fs::write(&path, super::super::EXAMPLE).expect("default config");
        let old = update(&path, None).expect("read");
        let new = Preferences {
            gpu: old.gpu.clone(),
            outputs: old.outputs.clone(),
            capture: old.capture,
            mcp: false,
            rd_server: Some("127.0.0.1".parse().expect("loopback")),
            relative: !old.relative,
            accent: Some([0.5, 0.25, 1.]),
            unfocused_border_color: Some([0.2, 0.3, 0.4]),
            window_corner_radius: 0,
            animation: axial_wm::AnimationConfig {
                easing: [0.2, -0.2, 0.9, 1.1],
                grid_opacity: 0.15,
                mod_zoom: 0.75,
                duration_ms: 320,
            },
            initial_size: [axial_wm::Length::Full; 2],
            initial_position: axial_wm::InitialPosition::Avoid,
            keyboard: axial_core::KeyboardConfig {
                repeat_delay_ms: 450,
                repeat_rate: 32,
                layout: "us".into(),
                model: "pc105".into(),
                ..old.keyboard.clone()
            },
            shortcuts: axial_wm::Shortcuts {
                close: "Mod+X".into(),
                wmc: std::collections::BTreeMap::from([("Mod+M".into(), "move ".into())]),
                ..old.shortcuts.clone()
            },
            terminal: vec!["foot".into(), "--title=some title".into()],
            single_seat_apps: vec![std::env::current_exe().expect("test executable")],
            shaders: old.shaders.clone(),
            thumbnail_fps: Some(10),
        };
        update(&path, Some((old.clone(), new.clone()))).expect("edit");
        let saved = read(&path).expect("saved config");
        assert!(saved.contains("# relative follows the XDG Settings portal"));
        assert!(saved.contains("# Move, zoom, resize and visibility transitions"));
        let initial: Config = serde_saphyr::from_str(super::super::EXAMPLE).expect("original");
        let wm = initial.clone().apply(&mut Options::default()).expect("WM");
        let (written, _) = Config::load(Some(&path), true).expect("edited YAML");
        let (live, _, report) = initial.prepare(written.clone(), &wm).expect("hot reload");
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
    fn gpu_override_is_restart_only_and_automatic_removes_it() {
        let dir = tempfile::tempdir().expect("config directory");
        let path = dir.path().join("config.yaml");
        fs::write(&path, super::super::EXAMPLE).expect("default config");
        let auto = update(&path, None).expect("read");
        let manual = Preferences {
            gpu: Some("/dev/dri/by-path/pci-0000:00:02.0-render".into()),
            ..auto.clone()
        };
        update(&path, Some((auto.clone(), manual.clone()))).expect("pin");
        assert_eq!(update(&path, None).expect("read pin"), manual);
        let (saved, _) = Config::load(Some(&path), true).expect("saved");
        let wm = Config::default()
            .apply(&mut Options::default())
            .expect("WM");
        let (live, _, report) = Config::default().prepare(saved, &wm).expect("reload");
        assert_eq!(report.restart, ["gpu"]);
        assert_eq!(live.gpu, None);
        update(&path, Some((manual, auto))).expect("automatic");
        let saved = read(&path).expect("saved");
        assert!(!saved.lines().any(|line| line.starts_with("gpu:")));
        assert!(saved.contains("# gpu: /dev/dri/by-path/"));
    }

    #[test]
    fn display_selection_round_trips_and_waits_for_restart() {
        let dir = tempfile::tempdir().expect("config directory");
        let path = dir.path().join("config.yaml");
        fs::write(&path, super::super::EXAMPLE).expect("default config");
        let auto = update(&path, None).expect("load automatic config");
        let mut fixed = auto.clone();
        fixed.outputs = serde_saphyr::from_str(
            "- { connector: card1-DP-1 }\n- { connector: card2-DP-1, hz: 60, origin: [-1920, 0] }",
        )
        .expect("mixed-card layout");
        update(&path, Some((auto.clone(), fixed.clone()))).expect("save outputs");
        let (saved, _) = Config::load(Some(&path), true).expect("saved");
        let mut session = Options::default();
        let wm = saved.clone().apply(&mut session).expect("startup");
        assert_eq!(session.output.as_ref(), fixed.outputs.first());
        assert_eq!(session.secondary, fixed.outputs[1..]);
        let (active, _, report) = Config::default().prepare(saved, &wm).expect("reload");
        assert!(active.outputs.is_empty());
        assert_eq!(report.restart, ["outputs"]);
        let mut reordered = fixed.clone();
        reordered.outputs.reverse();
        update(&path, Some((fixed, reordered.clone()))).expect("change primary");
        assert_eq!(update(&path, None).expect("reread"), reordered);
        update(&path, Some((reordered, auto.clone()))).expect("restore automatic");
        assert_eq!(update(&path, None).expect("reread"), auto);
        assert!(
            read(&path)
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
        assert_eq!(read(&path).expect("unchanged file"), source);
        let mut next = old.clone();
        next.unfocused_border_color = Some([0.0, 1.1, 1.0]);
        assert!(update(&path, Some((old.clone(), next))).is_err());
        assert_eq!(read(&path).expect("unchanged file"), source);
        let mut next = old.clone();
        next.shortcuts.terminal = next.shortcuts.close.clone();
        assert!(update(&path, Some((old.clone(), next))).is_err());
        assert_eq!(read(&path).expect("unchanged file"), source);
        let mut next = old.clone();
        next.shaders.grid = Some("missing.slang".into());
        assert!(update(&path, Some((old, next))).is_err());
        assert_eq!(read(&path).expect("unchanged file"), source);
    }

    #[test]
    fn application_edits_preserve_arguments_media_overrides_and_palette_spaces() {
        use axial_wm::{KeyAction, Media};
        let dir = tempfile::tempdir().expect("config directory");
        let path = dir.path().join("config.yaml");
        fs::write(&path, super::super::EXAMPLE).expect("example");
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
        let new = Preferences {
            animation: axial_wm::AnimationConfig {
                easing: [0., 0., 1., 1.],
                ..old.animation
            },
            keyboard: axial_core::KeyboardConfig {
                repeat_rate: 0,
                ..old.keyboard.clone()
            },
            ..old.clone()
        };
        update(&path, Some((old.clone(), new.clone()))).expect("write");
        assert_eq!(update(&path, None).expect("read"), new);
        assert!(!read(&path).expect("new config").contains("theme:"));
    }
}
