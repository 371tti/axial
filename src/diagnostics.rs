//! SDDM may replace the session's stderr log on the next login.
use std::{
    backtrace::Backtrace, fmt::Display, io::Write, panic, process, thread, time::SystemTime,
};

pub(super) fn install_panic_hook() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        record(
            "panic",
            format_args!("{info}\n{}", Backtrace::force_capture()),
        );
        previous(info);
    }));
}

pub(super) fn record(kind: &str, reason: impl Display) {
    // Never replace the original failure with an error from its diagnostic.
    if let Err(error) = write_report(kind, reason) {
        let _ = writeln!(
            std::io::stderr(),
            "axial: cannot save {kind} report: {error}"
        );
    }
}

fn write_report(kind: &str, reason: impl Display) -> crate::Result<()> {
    let dir = dirs::state_dir()
        .ok_or("missing user state directory")?
        .join("axial");
    std::fs::create_dir_all(&dir)?;
    // A private file and atomic rename keep the previous report on write failure.
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    writeln!(
        file,
        "axial {} {kind} unix={} pid={} thread={}\n{reason}",
        env!("CARGO_PKG_VERSION"),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_secs(),
        process::id(),
        thread::current().name().unwrap_or("<unnamed>"),
    )?;
    file.persist(dir.join(format!("last-{kind}.log")))?;
    Ok(())
}
