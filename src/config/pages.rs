use super::{Config, resolve_shaders, user_path};
use axial_core::Options;
use axial_ui::pages::{self, Page};
use std::{
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use yaml_edit::{Document, path::YamlPath};

pub fn open(page: Page, path: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    let path = path.or_else(user_path).ok_or("Cannot locate config.yaml")?;
    pages::run(page, std::path::absolute(&path)?, move |change| {
        update(&path, change).map_err(|e| e.to_string())
    })
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

// Edit only changed leaves. A command map is a value: replacing it also
// removes deleted shortcuts without treating user key names as YAML paths.
fn write_changes(doc: &Document, old: &Config, next: &Config) -> Result<(), Box<dyn Error>> {
    let old = serde_json::to_value(old)?;
    let next = serde_json::to_value(next)?;
    let set = |path: &str, value: &serde_json::Value| -> Result<(), Box<dyn Error>> {
        let item: Document = format!("value: {value}\n").parse()?;
        doc.try_set_path(path, item.get("value").ok_or("Invalid YAML value")?)?;
        Ok(())
    };
    for (key, value) in next.as_object().expect("config fields") {
        if old[key] == *value {
            continue;
        }
        if matches!(
            key.as_str(),
            "shortcuts" | "animation" | "keyboard" | "shaders"
        ) {
            let section = value.as_object().expect("named configuration fields");
            for (field, new) in section {
                if old[key][field] != *new {
                    set(&format!("{key}.{field}"), new)?;
                }
            }
        } else {
            set(key, value)?;
        }
    }
    Ok(())
}

fn update(path: &Path, change: Option<(&Config, &Config)>) -> Result<Config, Box<dyn Error>> {
    let source = read(path)?;
    let current: Config = if source.is_empty() {
        Config::default()
    } else {
        serde_saphyr::from_str(&source)?
    };
    current.validate_colors()?;
    current.animation.validate()?;
    let Some((original, next)) = change else {
        return Ok(current);
    };
    if original != &current {
        return Err("Settings changed on disk. Reload before saving.".into());
    }
    if &current == next {
        return Ok(current);
    }
    let doc = if source.is_empty() {
        Document::new_mapping()
    } else {
        source.parse()?
    };
    write_changes(&doc, &current, next)?;
    let output = doc.to_string();
    // Never replace a hand-written file if the lossless edit changed other settings.
    let mut candidate: Config = serde_saphyr::from_str(&output)?;
    if &candidate != next {
        return Err("Cannot safely update this YAML layout. Edit config.yaml directly.".into());
    }
    resolve_shaders(&mut candidate, path);
    candidate.keyboard.check_keymap()?;
    candidate.apply(&mut Options::default())?;

    let path = if path.is_symlink() {
        path.canonicalize()?
    } else {
        std::path::absolute(path)?
    };
    let parent = path.parent().ok_or("Invalid configuration path")?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(output.as_bytes())?;
    if read(&path)? != source {
        return Err("Configuration changed on disk. Reload before saving.".into());
    }
    temp.persist(path)?;
    Ok(next.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_wm::{AxialWm, config::Theme};

    #[test]
    fn editing_the_example_keeps_comments_and_rejects_stale_writes() {
        let dir = tempfile::tempdir().expect("config directory");
        let path = dir.path().join("config.yaml");
        fs::write(&path, super::super::EXAMPLE).expect("default config");
        let old = update(&path, None).expect("read");
        let new = Config {
            capture: old.capture,
            mcp: false,
            rd_server: Some("127.0.0.1".parse().expect("loopback")),
            theme: Theme::Relative,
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
            ..old.clone()
        };
        update(&path, Some((&old, &new))).expect("edit");
        let saved = read(&path).expect("saved config");
        assert!(saved.contains("# relative follows the XDG Settings portal"));
        assert!(saved.contains("# Move, zoom, resize and visibility transitions"));
        let initial: Config = serde_saphyr::from_str(super::super::EXAMPLE).expect("original");
        let wm = AxialWm::new(initial.apply(&mut Options::default()).expect("WM"));
        let (written, _) = crate::config::load(Some(&path), true).expect("edited YAML");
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
        assert!(update(&path, Some((&old, &old))).is_err());
        assert_eq!(update(&path, None).expect("reread"), new);
        update(&path, Some((&new, &old))).expect("reset");
        assert_eq!(update(&path, None).expect("reset config"), old);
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
        assert!(update(&path, Some((&old, &next))).is_err());
        assert_eq!(read(&path).expect("unchanged file"), source);
        let mut next = old.clone();
        next.unfocused_border_color = Some([0.0, 1.1, 1.0]);
        assert!(update(&path, Some((&old, &next))).is_err());
        assert_eq!(read(&path).expect("unchanged file"), source);
        let mut next = old.clone();
        next.shortcuts.terminal = next.shortcuts.close.clone();
        assert!(update(&path, Some((&old, &next))).is_err());
        assert_eq!(read(&path).expect("unchanged file"), source);
        let mut next = old.clone();
        next.shaders.grid = Some("missing.slang".into());
        assert!(update(&path, Some((&old, &next))).is_err());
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
        update(&path, Some((&before, &next))).expect("apply commands");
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
        update(&path, Some((&old, &new))).expect("save");
        assert_eq!(update(&path, None).expect("reload"), new);
        update(&path, Some((&new, &old))).expect("restore defaults");
        assert_eq!(update(&path, None).expect("reread"), old);
    }

    #[test]
    fn saving_without_a_file_adds_only_overrides() {
        let dir = tempfile::tempdir().expect("config directory");
        let path = dir.path().join("sub/config.yaml");
        let old = update(&path, None).expect("defaults");
        let new = Config {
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
        update(&path, Some((&old, &new))).expect("write");
        assert_eq!(update(&path, None).expect("read"), new);
        assert!(!read(&path).expect("new config").contains("theme:"));
    }
}
