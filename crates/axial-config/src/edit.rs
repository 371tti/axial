use crate::{ClientSync, Config, OutputConfig};
use serde_json::Value;
use std::{
    collections::BTreeMap,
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

// App IDs are literal keys (often dotted). Keep comments on untouched rules.
fn write_clients(
    doc: &Document,
    current: &BTreeMap<String, ClientSync>,
    next: &BTreeMap<String, ClientSync>,
) {
    const KEY: &str = "client_sync";
    if next.is_empty() {
        doc.remove(KEY);
        return;
    }
    let existing = doc.get_mapping(KEY);
    let create = existing.is_none();
    let rules = existing.unwrap_or_default();
    for (id, policy) in next {
        if current.get(id) == Some(policy) {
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
    for id in current.keys() {
        if !next.contains_key(id) {
            rules.remove(id.as_str());
        }
    }
    if create {
        doc.set(KEY, rules);
    }
}

fn output_list(outputs: &[OutputConfig]) -> Sequence {
    if outputs.is_empty() {
        return Sequence::new_flow();
    }
    let list = Sequence::new();
    for output in outputs {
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
        list.push(row);
    }
    list
}

// Update changed leaves and check the entire result before handing it to the file writer.
fn edited_yaml(source: &str, current: &Config, next: &Config) -> Result<String, Box<dyn Error>> {
    let doc = if source.is_empty() {
        Document::new_mapping()
    } else {
        source.parse()?
    };
    let old = serde_json::to_value(current)?;
    let new = serde_json::to_value(next)?;
    let write = |key: &str, value: &Value| -> Result<(), Box<dyn Error>> {
        let item: Document = format!("value: {value}\n").parse()?;
        doc.try_set_path(key, item.get("value").ok_or("Invalid YAML value")?)?;
        Ok(())
    };
    for (key, value) in new
        .as_object()
        .expect("Config must serialize as an object for field-by-field YAML edits")
    {
        if old[key] == *value {
            continue;
        }
        match (key.as_str(), value) {
            ("gpu" | "accent", Value::Null) => {
                doc.remove(key);
            }
            ("client_sync", _) => write_clients(&doc, &current.client_sync, &next.client_sync),
            // Connector names are also literal keys. Replace each map as a whole.
            ("rotations" | "subpixel", _) => write(key, value)?,
            (_, Value::Object(section)) => {
                for (field, leaf) in section {
                    if old[key][field] != *leaf {
                        write(&format!("{key}.{field}"), leaf)?;
                    }
                }
            }
            _ => write(key, value)?,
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
        doc.set("outputs", output_list(&next.outputs));
    }
    let output = doc.to_string();
    if serde_saphyr::from_str::<Config>(&output)? != *next {
        return Err("Cannot safely update this YAML layout. Edit config.yaml directly.".into());
    }
    Ok(output)
}

/// Load editable values, preserving relative shader paths as written.
pub fn load(path: &Path) -> Result<Config, Box<dyn Error>> {
    parse(&read(path)?)
}

fn parse(source: &str) -> Result<Config, Box<dyn Error>> {
    let current: Config = if source.is_empty() {
        Config::default()
    } else {
        serde_saphyr::from_str(source)?
    };
    current.validate_colors()?;
    current.animation.validate()?;
    current.mcp_defaults.validate()?;
    crate::validate_physical_seats(&current.physical_seats)?;
    Ok(current)
}

/// Apply the changes since `original` to the latest YAML, preserving comments.
/// Validate the temporary file in the target directory before replacing the original.
pub fn save(
    path: &Path,
    original: &Config,
    next: &Config,
    validate: impl FnOnce(&Path) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let source = read(path)?;
    if *original != parse(&source)? {
        return Err("Settings changed on disk. Reload before saving.".into());
    }
    if original == next {
        return Ok(());
    }
    let output = edited_yaml(&source, original, next)?;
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
    // Validation can run another process. Even a comment-only edit during that
    // time invalidates the source used to prepare the temporary file.
    if read(&path)? != source {
        return Err("Configuration changed on disk. Reload before saving.".into());
    }
    temp.persist(path)?;
    Ok(())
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
        let output = edited_yaml(text, &old, &next)?;
        assert_eq!(serde_saphyr::from_str::<Config>(&output)?, next);
        if text.contains("# saved rule") {
            assert!(output.contains("# saved rule"));
        }
    }
    Ok(())
}

#[test]
fn edits_during_validation_preserve_new_comments() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.yaml");
    fs::write(&path, "mcp: true\n")?;
    let current = Config::default();
    let next = Config {
        mcp: false,
        ..current.clone()
    };
    let external = "mcp: true # added during validation\n";
    let result = save(&path, &current, &next, |_| {
        fs::write(&path, external)?;
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path)?, external);
    Ok(())
}
