#![cfg(unix)]

use std::{fs, io, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn axial(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_axial"));
    command
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_STATE_HOME", home.join("state"));
    command
}

#[test]
fn report_works_offline_and_exports_only_axial_diagnostics() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    fs::create_dir_all(home.join("config/axial"))?;
    fs::write(home.join("config/axial/config.yaml"), "private-config: [")?;
    let empty = axial(home).arg("report").output()?;
    assert!(empty.status.success(), "{empty:?}");
    assert!(String::from_utf8_lossy(&empty.stdout).contains(env!("CARGO_PKG_VERSION")));

    let state = home.join("state/axial");
    fs::create_dir_all(&state)?;
    fs::write(
        state.join("last-panic.log"),
        format!(
            "axial 0.1.2 panic unix=1700000000 pid=42 thread=main\npanic at {}/src/main.rs\n",
            home.display()
        ),
    )?;
    fs::write(
        state.join("last-session-error.log"),
        "axial 0.2.1 session-error unix=1700000010 pid=43 thread=main\nfailed to import buffer\n",
    )?;
    fs::write(state.join("last-other.log"), "private-other")?;
    let sddm = home.join(".local/share/sddm");
    fs::create_dir_all(&sddm)?;
    fs::write(sddm.join("wayland-session.log"), "private-stderr")?;

    let path = home.join("issue.txt");
    let save = || axial(home).args(["report", "-o"]).arg(&path).output();
    let saved = save()?;
    assert!(saved.status.success(), "{saved:?}");
    assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
    let text = fs::read_to_string(&path)?;
    for value in [
        "0.1.2",
        "1700000000",
        "src/main.rs",
        "0.2.1",
        "1700000010",
        "failed to import buffer",
    ] {
        assert!(text.contains(value), "missing {value}");
    }
    assert!(!text.contains(home.to_string_lossy().as_ref()));
    assert!(!text.contains("private-"));

    fs::write(&path, "existing notes")?;
    assert!(!save()?.status.success());
    assert_eq!(fs::read_to_string(&path)?, "existing notes");
    Ok(())
}

#[test]
fn failed_desktop_start_is_visible_in_the_next_report() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    fs::create_dir_all(home.join("config/axial"))?;
    fs::write(home.join("config/axial/config.yaml"), "ime: inherit\n")?;
    let version = axial(home).arg("--version").output()?;
    let version = String::from_utf8_lossy(&version.stdout);
    let version = version.trim();
    let (_, build) = version
        .split_once(" build=")
        .expect("missing build identifier");
    assert!(!build.is_empty());
    if let Some(id) = option_env!("AXIAL_BUILD_ID") {
        assert_eq!(build, id);
    }
    let failed = axial(home)
        .env("AXIAL_BUILD_ID", "ignored-at-runtime")
        .env("XDG_RUNTIME_DIR", home)
        .args(["--headless", "32x32", "--hz", "1001"])
        .output()?;
    assert!(!failed.status.success());
    let reason = "headless refresh must be 1..=1000 Hz";
    assert!(
        fs::read_to_string(home.join("state/axial/last-headless-session-error.log"))?
            .contains(reason)
    );
    let preview = axial(home).arg("report").output()?;
    assert!(preview.status.success(), "{preview:?}");
    let text = String::from_utf8_lossy(&preview.stdout);
    assert!(text.contains(&format!("[Session] {version} ")));
    assert!(text.lines().next().is_some_and(|line| line.contains(build)));
    assert!(!text.contains("ignored-at-runtime"));
    assert_eq!(text.matches(reason).count(), 1);
    for field in [
        "Kernel:",
        "backend=headless",
        "margin_us=",
        "Open file descriptors:",
    ] {
        assert_eq!(text.matches(field).count(), 1, "{field}");
    }

    // Changing the runtime environment after a crash must not relabel the incident.
    let next = axial(home)
        .env("XDG_SESSION_TYPE", "tty")
        .arg("report")
        .output()?;
    let next = String::from_utf8_lossy(&next.stdout);
    assert!(next.contains("[Current environment]"));
    assert!(next.contains("XDG session type: tty"));
    assert_eq!(next.matches("Kernel:").count(), 2);

    // A parse error may quote any part of the source file, even on its first line.
    fs::write(
        home.join("config/axial/config.yaml"),
        "capture: PRIVATE_CONFIG_VALUE\n",
    )?;
    let invalid = axial(home).output()?;
    assert!(!invalid.status.success());
    let preview = axial(home).arg("report").output()?;
    let text = String::from_utf8_lossy(&preview.stdout);
    assert!(text.contains("axial --check-config"));
    assert!(!text.contains("PRIVATE_CONFIG_VALUE"));
    assert!(text.contains(reason));
    Ok(())
}
