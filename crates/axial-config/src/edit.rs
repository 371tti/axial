use crate::Config;
use std::{
    error::Error,
    fs,
    io::{self, Write},
    path::Path,
};
use yaml_edit::{Document, Mapping, Sequence, path::YamlPath};

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

// Update only changed leaves. A complete read-back below verifies that the
// lossless YAML edit preserved every other setting, including hand-written ones.
fn write_changes(doc: &Document, current: &Config, next: &Config) -> Result<(), Box<dyn Error>> {
    let old = serde_json::to_value(current)?;
    let new = serde_json::to_value(next)?;
    let write = |key: &str, value: &serde_json::Value| -> Result<(), Box<dyn Error>> {
        let item: Document = format!("value: {value}\n").parse()?;
        doc.try_set_path(key, item.get("value").ok_or("Invalid YAML value")?)?;
        Ok(())
    };
    for (key, value) in new.as_object().expect("named preferences") {
        if old[key] == *value {
            continue;
        }
        if value.is_null() && matches!(key.as_str(), "gpu" | "accent") {
            doc.remove(key);
        } else if key == "client_sync" {
            // App IDs are literal keys (often dotted), not dotted YAML paths.
            if next.client_sync.is_empty() {
                doc.remove(key);
                continue;
            }
            let existing = doc.get_mapping(key);
            let rules = existing.clone().unwrap_or_default();
            for (id, policy) in &next.client_sync {
                if current.client_sync.get(id) == Some(policy) {
                    continue;
                }
                let rule = Mapping::new_flow();
                if !policy.sync || policy.sync_period_us.is_none() {
                    rule.set("sync", policy.sync);
                }
                if let Some(us) = policy.sync_period_us {
                    rule.set("sync_period_us", us.get());
                }
                rules.set(id.as_str(), rule);
            }
            for id in current.client_sync.keys() {
                if !next.client_sync.contains_key(id) {
                    rules.remove(id.as_str());
                }
            }
            if existing.is_none() {
                doc.set(key, rules);
            }
        } else if let Some(section) = value
            .as_object()
            .filter(|_| !matches!(key.as_str(), "rotations" | "subpixel"))
        {
            for (field, leaf) in section {
                if old[key][field] != *leaf {
                    write(&format!("{key}.{field}"), leaf)?;
                }
            }
        } else {
            write(key, value)?;
        }
    }
    if current.initial_size != next.initial_size {
        let size = Sequence::new_flow();
        for length in next.initial_size {
            size.push(length.to_string());
        }
        doc.set("initial_size", size);
    }
    if current.outputs != next.outputs {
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
            if !output.sync {
                row.set("sync", false);
            }
            if output.sync_priority != 0 {
                row.set("sync_priority", output.sync_priority);
            }
            if let Some(period) = output.sync_period_us {
                row.set("sync_period_us", period.get());
            }
            outputs.push(row);
        }
        doc.set("outputs", outputs);
    }
    Ok(())
}

pub fn update(
    validate: impl FnOnce(&Path) -> Result<(), Box<dyn Error>>,
    path: &Path,
    change: Option<(Config, Config)>,
) -> Result<Config, Box<dyn Error>> {
    let source = read(path)?;
    let current: Config = if source.is_empty() {
        Config::default()
    } else {
        serde_saphyr::from_str(&source)?
    };
    current.validate_colors()?;
    current.validate_client_sync()?;
    current.animation.validate()?;
    current.mcp_defaults.validate()?;
    crate::validate_physical_seats(&current.physical_seats)?;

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
    write_changes(&doc, &current, &next)?;
    let output = doc.to_string();
    // Never replace a hand-written file if the lossless edit changed other settings.
    if serde_saphyr::from_str::<Config>(&output)? != next {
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
    validate(temp.path())?;
    if read(&path)? != source {
        return Err("Configuration changed on disk. Reload before saving.".into());
    }
    temp.persist(path)?;
    Ok(next)
}

#[cfg(test)]
#[test]
fn client_sync_preserves_literal_app_ids_and_removes_stale_entries() -> Result<(), Box<dyn Error>> {
    for text in [
        "client_sync: {old: {sync: false}}",
        "client_sync:\n  old: {sync: false}\n  org.keep.App: {sync: false} # saved rule\n",
    ] {
        let old: Config = serde_saphyr::from_str(text)?;
        let mut next = old.clone();
        next.client_sync.remove("old");
        next.client_sync.insert(
            "org.example.Player".into(),
            serde_saphyr::from_str("{sync_period_us: 33333}")?,
        );
        let doc: Document = text.parse()?;
        write_changes(&doc, &old, &next)?;
        assert_eq!(serde_saphyr::from_str::<Config>(&doc.to_string())?, next);
        if text.contains("# saved rule") {
            assert!(doc.to_string().contains("# saved rule"));
        }
    }
    Ok(())
}
