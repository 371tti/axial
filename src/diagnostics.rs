//! Session stderr includes other applications. Only explicitly selected events go into reports.
mod export;
mod system;
pub(super) use export::report;

use crate::Result;
use jiff::Timestamp;
use std::{
    backtrace::Backtrace,
    collections::VecDeque,
    fmt::{Display, Write as _},
    fs,
    io::{self, Write},
    panic,
    path::PathBuf,
    process,
    sync::{
        LazyLock, Mutex, OnceLock,
        mpsc::{self, SyncSender},
    },
    thread,
};

// Read the running image once, before any panic handler needs the identifier.
pub(super) fn version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let mut text = format!("{} build=", env!("CARGO_PKG_VERSION"));
        if let Some(id) = option_env!("AXIAL_BUILD_ID") {
            text.push_str(id);
        } else if let Some(id) = buildid::build_id() {
            text.push_str("elf-");
            for byte in id {
                let _ = write!(text, "{byte:02x}");
            }
        } else {
            text.push_str("unavailable");
        }
        text
    });
    &VERSION
}

const ENVIRONMENT: &str = "[Environment]\n";
static SESSION: OnceLock<Session> = OnceLock::new();

fn directory() -> Result<PathBuf> {
    Ok(dirs::state_dir()
        .ok_or("missing user state directory")?
        .join("axial"))
}

fn save(name: &str, text: &str) -> Result<()> {
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    file.write_all(text.as_bytes())?;
    file.persist(dir.join(name))?;
    Ok(())
}

#[derive(Default, Clone)]
struct History {
    startup: String,
    recent: VecDeque<(Timestamp, String, u64)>,
    wake: Option<SyncSender<()>>,
}

struct Session {
    environment: String,
    id: String,
    headless: bool,
    history: Mutex<History>,
    resources: OnceLock<String>,
}

impl Session {
    fn history(&self) -> std::sync::MutexGuard<'_, History> {
        self.history.lock().expect("diagnostic history poisoned")
    }

    fn snapshot(&self) -> String {
        // Panic reporting also reads this snapshot. Never format events or do I/O
        // while holding the lock, even on the background writer.
        let history = self.history().clone();
        let mut text = format!(
            "{}\n[Startup]{}\n\n{}\n",
            self.environment, history.startup, self.id
        );
        for (time, message, count) in &history.recent {
            let _ = write!(text, "{time:.3} {message}");
            if *count > 1 {
                let _ = write!(text, " (x{count})");
            }
            text.push('\n');
        }
        text
    }

    fn record(&self, kind: &str, reason: impl Display) {
        let context = self.snapshot();
        let text = format!(
            "{context}\n[{kind}] {:.3} thread={}\n{}{reason}\n",
            Timestamp::now(),
            thread::current().name().unwrap_or("<unnamed>"),
            self.resources.get_or_init(system::resources)
        );
        let prefix = if self.headless {
            "last-headless"
        } else {
            "last"
        };
        if let Err(error) = save(&format!("{prefix}-{kind}.log"), &text) {
            let _ = writeln!(io::stderr(), "axial: cannot save {kind} report: {error}");
        }
    }
}

impl log::Log for Session {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        matches!(metadata.target(), "axial.report" | "axial.startup")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let mut message = record.args().to_string().replace(['\n', '\r'], " ");
        // Leave room for the incident and its backtrace even after a burst of errors.
        if message.len() > 2048 {
            message.truncate(message.floor_char_boundary(2048));
            message.push_str(" [truncated]");
        }
        let now = Timestamp::now();
        let mut history = self.history();
        if record.target() == "axial.startup" {
            history.startup.push('\n');
            history.startup.push_str(&message);
        } else if let Some((time, last, count)) = history.recent.back_mut()
            && *last == message
        {
            *time = now;
            *count += 1;
        } else {
            if history.recent.len() == 32 {
                history.recent.pop_front();
            }
            history.recent.push_back((now, message, 1));
        }
        // A pending wake already covers the latest snapshot. Never wait for disk here.
        if let Some(wake) = &history.wake {
            let _ = wake.try_send(());
        }
    }

    fn flush(&self) {}
}

pub(super) struct Writer(Option<thread::JoinHandle<()>>);

impl Drop for Writer {
    fn drop(&mut self) {
        if let Some(worker) = self.0.take() {
            session().history().wake = None;
            if worker.join().is_err() {
                eprintln!("axial: diagnostic writer panicked");
            }
        }
    }
}

fn session() -> &'static Session {
    SESSION
        .get()
        .expect("desktop diagnostics initialized before runtime")
}

pub(super) fn install_panic_hook(headless: bool) {
    let backend = if headless { "headless" } else { "DRM" };
    let version = version();
    eprintln!("Axial {version} backend={backend}");
    let session = SESSION.get_or_init(|| Session {
        environment: format!("{ENVIRONMENT}{}", system::environment()),
        id: format!(
            "[Session] axial {version} pid={} started={:.3} backend={backend} debug_assertions={}",
            process::id(),
            Timestamp::now(),
            cfg!(debug_assertions)
        ),
        headless,
        history: Mutex::default(),
        resources: OnceLock::new(),
    });
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        session.record(
            "panic",
            format_args!("{info}\n{}", Backtrace::force_capture()),
        );
        previous(info);
    }));
}

pub(super) fn warn(message: impl Display) {
    log::warn!(target: "axial.report", "{message}");
    eprintln!("axial: {message}");
}

pub(super) fn capture_resources() {
    session().resources.get_or_init(system::resources);
}

pub(super) fn session_error(error: impl Display) {
    session().record("session-error", error);
}

pub(super) fn begin() -> Writer {
    let session = session();
    let (wake, rx) = mpsc::sync_channel(1);
    session.history().wake = Some(wake);
    log::set_logger(session).expect("Axial installs its diagnostic logger once");
    log::set_max_level(log::LevelFilter::Info);
    let worker = thread::Builder::new()
        .name("diagnostics".into())
        .spawn(move || {
            let name = if session.headless {
                "last-headless.log"
            } else {
                "last-session.log"
            };
            if !session.headless
                && let Ok(dir) = directory()
                && let Err(e) = fs::rename(dir.join(name), dir.join("previous-session.log"))
                && e.kind() != io::ErrorKind::NotFound
            {
                eprintln!("axial: cannot retain previous session: {e}");
            }
            for () in rx {
                let text = session.snapshot();
                if let Err(e) = save(name, &text) {
                    eprintln!("axial: cannot save {name}: {e}");
                    break;
                }
            }
        });
    Writer(
        worker
            .inspect_err(|e| eprintln!("axial: cannot start diagnostic writer: {e}"))
            .ok(),
    )
}
