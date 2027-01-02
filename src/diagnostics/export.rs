use super::{ENVIRONMENT, Result, directory, system, version};
use jiff::Timestamp;
use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

fn read_log(path: &Path) -> Result<Option<String>> {
    let opened = fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path);
    let file = match opened {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !file.metadata()?.is_file() {
        return Err(format!("{} is not a regular file", path.display()).into());
    }
    const LIMIT: u64 = 128 * 1024;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    let truncated = bytes.len() as u64 > LIMIT;
    bytes.truncate(LIMIT as usize);
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        text.push_str("\n[truncated]");
    }
    Ok(Some(text))
}

pub(crate) fn report(output: Option<&Path>) -> Result<()> {
    let dir = directory()?;
    let mut text = format!(
        "Axial report {} generated={:.3}\n",
        version(),
        Timestamp::now()
    );
    let mut sections = HashMap::new();
    let mut found = false;
    for name in [
        "last-panic.log",
        "last-session-error.log",
        "last-session.log",
        "previous-session.log",
        "last-headless-panic.log",
        "last-headless-session-error.log",
        "last-headless.log",
    ] {
        let Some(log) = read_log(&dir.join(name))? else {
            continue;
        };
        found = true;
        writeln!(text, "\n--- {name} ---")?;
        if !log.starts_with(ENVIRONMENT) {
            writeln!(text, "{}", log.trim_end())?;
            continue;
        }
        // Only the three generated headings are structured. Preserve multiline errors verbatim.
        for (label, part) in ["Environment", "Startup", "Session", "Incident"]
            .into_iter()
            .zip(log.trim_end().splitn(4, "\n\n"))
        {
            if let Some(source) = sections.get(part) {
                writeln!(text, "[{label}] see {source}")?;
            } else {
                writeln!(text, "{part}")?;
                sections.insert(part.to_owned(), name);
            }
        }
    }
    if !found {
        writeln!(text, "No saved Axial diagnostics.")?;
    }
    let current = system::environment();
    let key = format!("{ENVIRONMENT}{}", current.trim_end());
    if let Some(source) = sections.get(&key) {
        writeln!(text, "\n[Current environment] same as {source}")?;
    } else {
        writeln!(text, "\n[Current environment]\n{current}")?;
    }
    if let Some(home) = dirs::home_dir().and_then(|p| p.into_os_string().into_string().ok())
        && home.len() > 1
    {
        text = text.replace(&home, "$HOME");
    }
    text.retain(|c| !c.is_control() || matches!(c, '\n' | '\t'));
    eprintln!(
        "Review paths, error messages and backtraces for private information before sharing."
    );
    if let Some(path) = output {
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().ok_or("expected an output filename")?)?;
        file.write_all(text.as_bytes())?;
        file.persist_noclobber(path)?;
    } else {
        io::stdout().lock().write_all(text.as_bytes())?;
    }
    Ok(())
}
