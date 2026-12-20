use super::{Config, Theme, user_path};
use axial_core::Options;
use axial_ui::pages::{self, Page, Preferences};
use std::{
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use yaml_edit::{Document, Mapping, Sequence};

pub fn open(page: Page, path: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    let path = path.or_else(user_path).ok_or("Cannot locate config.yaml")?;
    pages::run(page, move |change| {
        update(&path, change).map_err(|e| e.to_string())
    })
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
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
    let current = Preferences {
        relative: cfg.theme == Theme::Relative,
        accent: cfg.accent,
        easing: cfg.animation.easing,
    };
    let Some((original, next)) = change else {
        return Ok(current);
    };
    if original != current {
        return Err("Appearance changed on disk. Reload before saving.".into());
    }
    if current == next {
        return Ok(current);
    }
    let doc = if source.is_empty() {
        Document::new_mapping()
    } else {
        source.parse()?
    };
    if current.relative != next.relative {
        cfg.theme = if next.relative {
            Theme::Relative
        } else {
            Theme::Fixed
        };
        doc.set("theme", if next.relative { "relative" } else { "fixed" });
    }
    if current.accent != next.accent {
        cfg.accent = next.accent;
        if let Some(rgb) = next.accent {
            let accent = Sequence::new_flow();
            for channel in rgb {
                accent.push(channel);
            }
            doc.set("accent", accent);
        } else {
            doc.remove("accent");
        }
    }
    if current.easing != next.easing {
        cfg.animation.easing = next.easing;
        let easing = Sequence::new_flow();
        for value in next.easing {
            easing.push(value);
        }
        if let Some(animation) = doc.get_mapping("animation") {
            animation.set("easing", easing);
        } else {
            let animation = Mapping::new();
            animation.set("easing", easing);
            doc.set("animation", animation);
        }
    }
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
    Config::load(Some(temp.path()), true)?
        .0
        .apply(&mut Options::default())?;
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
            relative: !old.relative,
            accent: Some([0.5, 0.25, 1.]),
            easing: [0.2, -0.2, 0.9, 1.1],
        };
        update(&path, Some((old, new))).expect("edit");
        let saved = read(&path).expect("saved config");
        assert!(saved.contains("# relative follows the XDG Settings portal"));
        assert!(saved.contains("duration_ms:"));
        assert!(update(&path, Some((old, old))).is_err());
        assert_eq!(update(&path, None).expect("reread"), new);
        update(&path, Some((new, old))).expect("reset");
        assert_eq!(update(&path, None).expect("reset config"), old);
    }

    #[test]
    fn saving_without_a_file_adds_only_overrides() {
        let dir = tempfile::tempdir().expect("config directory");
        let path = dir.path().join("sub/config.yaml");
        let old = update(&path, None).expect("defaults");
        let new = Preferences {
            easing: [0., 0., 1., 1.],
            ..old
        };
        update(&path, Some((old, new))).expect("write");
        assert_eq!(update(&path, None).expect("read"), new);
        assert!(!read(&path).expect("new config").contains("theme:"));
    }
}
