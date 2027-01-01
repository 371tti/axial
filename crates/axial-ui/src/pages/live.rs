use super::*;
use axial_config::appearance::Appearance;
use std::{sync::Arc, time::Duration};

#[derive(Clone, Copy)]
pub(super) enum Source {
    File(Signal<PathBuf>),
    Sample(Signal<Rc<Preferences>>),
}

impl Source {
    pub fn path(self) -> Option<PathBuf> {
        match self {
            Self::File(path) => Some(path.get_untracked()),
            Self::Sample(_) => None,
        }
    }

    fn load(self) -> Result<Rc<Preferences>, String> {
        match self {
            Self::File(path) => edit::load(&path.get_untracked())
                .map(Rc::new)
                .map_err(|e| e.to_string()),
            Self::Sample(sample) => Ok(sample.get_untracked()),
        }
    }

    fn save(self, base: &Preferences, next: &Rc<Preferences>) -> Result<(), String> {
        match self {
            Self::File(path) => save_file(&path.get_untracked(), base, next),
            Self::Sample(sample) => {
                sample.set(next.clone());
                Ok(())
            }
        }
    }
}

// The disk snapshot only advances on successful validation and atomic replacement.
#[derive(Clone, Copy)]
pub(super) struct Draft {
    base: Signal<Option<Rc<Preferences>>>,
    pub palette: Memo<Option<Palette>>,
    values: Signal<Option<Rc<Preferences>>>,
    pub defaults: Signal<Rc<Preferences>>,
    pub message: Signal<String>,
    pub failed: Signal<bool>,
    pub source: Source,
    staged: bool,
}

impl Draft {
    pub fn new(source: Source) -> Self {
        let values = signal(None);
        let state = Self {
            base: signal(None),
            palette: Self::palette(values),
            values,
            defaults: signal(Rc::default()),
            message: signal(String::new()),
            failed: signal(false),
            source,
            staged: false,
        };
        state.reload(true);
        if let Some(path) = source.path() {
            if let Err(error) = watch(&path, state) {
                state.message.set(format!("Cannot watch file. {error}"));
            }
            on_close_request(move |event| {
                if !state.save() {
                    event.prevent();
                }
            });
        }
        effect(move || {
            if state.values.get() != state.base.get_untracked() {
                // Re-running this effect cancels its previous timer.
                set_timeout(Duration::from_millis(240), move || {
                    state.save();
                });
            }
        });
        state
    }

    fn palette(values: Signal<Option<Rc<Preferences>>>) -> Memo<Option<Palette>> {
        // Subscribe only once, on first use of Desktop, even across page changes.
        let desktop = std::cell::LazyCell::new(|| {
            let colors = shared_signal(None);
            let output = colors.clone();
            std::thread::spawn(move || {
                if let Err(e) = Appearance::watch(false, |appearance, _| {
                    output.set(Some(appearance.palette().unwrap_or_default()));
                    true
                }) {
                    eprintln!("axial-ui: desktop colors unavailable: {e}");
                }
            });
            colors
        });
        memo(move || {
            let p = values.get()?;
            if p.theme == Theme::Relative {
                desktop.get()
            } else {
                Some(Appearance::fixed(p.accent).palette().unwrap_or_default())
            }
        })
    }

    pub fn loaded(self) -> bool {
        self.values.with(Option::is_some)
    }

    pub fn snapshot(self) -> Rc<Preferences> {
        self.values
            .get_untracked()
            .expect("settings must load before taking a draft snapshot")
    }

    pub fn get(self) -> Rc<Preferences> {
        self.values
            .get()
            .expect("settings must load before editor controls read the draft")
    }

    // Only the main draft has a save timer and a close handler. A preview
    // edits a separate snapshot, never flushed by navigation or window close.
    pub fn stage(self) -> Self {
        let original = self.values.get_untracked();
        Self {
            base: signal(original.clone()),
            values: signal(original),
            message: signal(String::new()),
            failed: signal(false),
            staged: true,
            ..self
        }
    }

    pub fn reset(self) {
        self.values.set(self.base.get_untracked());
        self.message.set(String::new());
        self.failed.set(false);
    }

    pub fn change(self, update: impl FnOnce(&mut Preferences)) {
        let mut next = self.snapshot();
        update(Rc::make_mut(&mut next));
        self.publish(next);
    }

    // Edits such as renaming a shortcut can fail after removing the old key.
    // The draft and its save timer must only see the complete, accepted edit.
    pub fn try_change(
        self,
        update: impl FnOnce(&mut Preferences) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.snapshot();
        update(Rc::make_mut(&mut next))?;
        self.publish(next);
        Ok(())
    }

    fn publish(self, next: Rc<Preferences>) {
        if self.snapshot() == next {
            return;
        }
        self.message
            .set(if Some(&next) == self.base.get_untracked().as_ref() {
                String::new()
            } else if self.staged {
                "Not applied".into()
            } else {
                "Saving…".into()
            });
        self.failed.set(false);
        self.values.set(Some(next));
    }

    pub fn fail(self, error: String) {
        self.failed.set(true);
        self.message.set(error);
    }

    pub fn save(self) -> bool {
        let (Some(base), Some(next)) = (self.base.get_untracked(), self.values.get_untracked())
        else {
            return true;
        };
        if base == next {
            return true;
        }
        if let Err(error) = self.source.save(&base, &next) {
            self.fail(error);
            return false;
        }
        self.base.set(Some(next));
        self.failed.set(false);
        self.message.set("Saved to config.yaml".into());
        true
    }

    pub fn reload(self, discard: bool) {
        let disk = match self.source.load() {
            Ok(prefs) => Some(prefs),
            Err(error) => return self.fail(error),
        };
        if !discard {
            let base = self.base.get_untracked();
            if disk == base && !self.failed.get_untracked() {
                return;
            }
            if base != self.values.get_untracked() {
                return self.fail("File changed. Discard edits to load the new settings.".into());
            }
        }
        self.failed.set(false);
        self.base.set(disk.clone());
        self.values.set_if_changed(disk);
        self.message.set(if discard {
            String::new()
        } else {
            "Updated from disk".into()
        });
    }
}

fn watch(path: &Path, state: Draft) -> Result<(), Box<dyn std::error::Error>> {
    use nix::sys::inotify::{AddWatchFlags as Watch, InitFlags, Inotify};
    let parent = path.parent().ok_or("Missing config directory")?;
    let name = path
        .file_name()
        .ok_or("Missing config filename")?
        .to_owned();
    std::fs::create_dir_all(parent)?;
    let file = Arc::new(Inotify::init(InitFlags::IN_CLOEXEC)?);
    let wd = file.add_watch(
        parent,
        Watch::IN_CLOSE_WRITE | Watch::IN_MOVED_TO | Watch::IN_DELETE,
    )?;
    let cleanup = file.clone();
    on_cleanup(move || {
        let _ = cleanup.rm_watch(wd);
    });
    let notify = ui_channel(move |event: Result<(), String>| match event {
        Ok(()) => state.reload(false),
        Err(e) => state.message.set(e),
    });
    std::thread::spawn(move || {
        loop {
            match file.read_events() {
                Ok(events) => {
                    if events.iter().any(|e| e.mask.contains(Watch::IN_IGNORED)) {
                        break;
                    }
                    if events.iter().any(|e| {
                        e.name.as_ref() == Some(&name) || e.mask.contains(Watch::IN_Q_OVERFLOW)
                    }) {
                        notify.send(Ok(()));
                    }
                }
                Err(nix::errno::Errno::EINTR) => continue,
                Err(error) => {
                    notify.send(Err(format!("File watch stopped. {error}")));
                    break;
                }
            }
        }
    });
    Ok(())
}

#[test]
fn a_trial_is_isolated_from_live_saves_and_can_be_cancelled() {
    let (_, owner) = create_root(|| {
        let sample = signal(Rc::default());
        let live = Draft::new(Source::Sample(sample));
        let trial = live.stage();
        let external = Rc::new(Preferences {
            window_corner_radius: 2,
            ..Preferences::default()
        });
        sample.set(external.clone());
        trial.change(|p| p.client_scheduling = axial_config::ClientScheduling::Hybrid);
        assert!(live.save());
        assert_eq!(sample.get(), external);
        trial.reset();
        assert_eq!(trial.get(), live.get());
        assert!(trial.save());
        assert_eq!(sample.get(), external);
    });
    owner.dispose();
}
