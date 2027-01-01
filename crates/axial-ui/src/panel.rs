mod details;
mod stats;
mod view;

use crate::{
    config::action,
    editor::{Editor, Line},
    pages,
};
use anti_webui::{
    core::{platform::PlatformRequest, tree::with_doc},
    prelude::*,
};
use axial_config::wmc::{Action, Config};
use axial_management::command::{Candidate, complete_command, resolve};
use axial_management::{Execution, PanelRequest, Reply, State, ViewportStats, WindowInfo};
use std::{io, rc::Rc, thread};

type Error = Box<dyn std::error::Error>;

pub fn run(initial: String, output: String) -> Result<(), Error> {
    let mut config = Config::load(None)?;
    let mut replies =
        serde_json::Deserializer::from_reader(io::BufReader::new(io::stdin())).into_iter::<Reply>();
    // The opening state also tells us how much space the owning Viewport has.
    let Some(Reply::Context {
        mut history,
        recent,
    }) = replies.next().transpose()?
    else {
        return Err("missing command history".into());
    };
    history.truncate(config.history_limit);
    let state = loop {
        match replies.next().transpose()? {
            Some(Reply::Palette(colors)) => config.desktop = colors,
            Some(Reply::State(state)) => break state,
            _ => return Err("missing initial window state".into()),
        }
    };
    let [w, h] = state.view.size().map(|d| d as i32);
    let (width, top) = ((w - w / 25).min(760), (h / 6).min(180));
    pages::register_fonts()?;
    crate::layer::run(output, width, top, move || {
        let panel = Panel::new(config, initial, state, history, recent, true);
        let tx = ui_channel(move |reply| match reply {
            Some(Reply::State(state)) => {
                if panel.info.with_untracked(|info| {
                    matches!(info, Some(Details::Window(i)) if state.window(i.window.id).is_none())
                }) {
                    panel.info.set(None);
                }
                panel.cycle.set(None);
                panel.state.set(Rc::new(state))
            }
            Some(Reply::Info(info)) => {
                panel.pending.set(false);
                panel.cycle.set(None);
                panel.info.set(Some(Details::Window(Rc::from(info))));
            }
            Some(Reply::Stats { report, periodic }) => {
                // An update already in the pipe must not reopen a dismissed panel.
                // A named target can be recreated between preview and execution.
                // Only a command response resolves that name and clears pending.
                if !periodic && panel.watching().is_some() {
                    panel.pending.set(false);
                    panel.info.set(Some(Details::Stats(Rc::from(report))));
                } else if periodic
                    && !panel.pending.get_untracked()
                    && panel.watching() == Some(report.viewport)
                {
                    panel.info.set(Some(Details::Stats(Rc::from(report))));
                }
            }
            Some(Reply::StatsStopped { viewport, reason }) => {
                if !panel.pending.get_untracked() && panel.watching() == Some(viewport) {
                    panel.info.set(None);
                    panel.error.set(Some(reason));
                }
            }
            Some(Reply::Palette(colors)) => panel.config.update(|config| config.desktop = colors),
            Some(Reply::Rejected(reason)) => {
                panel.pending.set(false);
                panel.info.set(None);
                panel.error.set(Some(reason))
            }
            Some(Reply::Applied) | None => quit(),
            Some(Reply::Context { .. }) => {
                eprintln!("axial-ui: received a second command panel context after startup");
                quit()
            }
        });
        thread::spawn(move || {
            for reply in replies {
                match reply {
                    Ok(reply) => tx.send(Some(reply)),
                    Err(e) => {
                        eprintln!("axial-ui: {e}");
                        break;
                    }
                }
            }
            tx.send(None);
        });
        panel.view(width as f32, (h - top - 8) as f32)
    })
}

pub fn preview(initial: &str, state: State) -> Div {
    let config = Config::defaults();
    Panel::new(config, initial.into(), state, vec![], vec![], false).view(760., 420.)
}

#[derive(Clone, PartialEq)]
struct Choice {
    base: Line,
    index: usize,
    highlight: bool,
}

#[derive(Clone, Copy)]
struct Panel {
    input: NodeRef,
    config: Signal<Config>,
    state: Signal<Rc<State>>,
    editor: Signal<Editor>,
    cycle: Signal<Option<Choice>>,
    candidates: Memo<Vec<Candidate>>,
    plan: Memo<Result<axial_management::Plan, String>>,
    pending: Signal<bool>,
    info: Signal<Option<Details>>,
    error: Signal<Option<String>>,
    live: bool,
}

#[derive(Clone)]
enum Details {
    Window(Rc<WindowInfo>),
    Waiting(usize),
    Stats(Rc<ViewportStats>),
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

impl Panel {
    fn new(
        config: Config,
        initial: String,
        state: State,
        history: Vec<String>,
        recent: Vec<u64>,
        live: bool,
    ) -> Self {
        let mut editor = Editor::default();
        editor.line = Line::new(initial);
        editor.auto_pairs = config.completion;
        editor.history = history;
        let editor = signal(editor);
        let state = signal(Rc::new(state));
        let cycle = signal(None::<Choice>);
        let base = memo(move || {
            cycle
                .get()
                .map_or_else(|| editor.with(|e| e.line.clone()), |choice| choice.base)
        });
        let completion = config.completion;
        let candidates = memo(move || {
            if !completion {
                return Vec::new();
            }
            base.with(|line| {
                let mut items = complete_command(&line.text, line.cursor, &state.get(), &recent);
                items.retain(|item| line.text[item.range.clone()] != item.reference);
                items
            })
        });
        let plan = memo(move || editor.with(|e| resolve(&e.line.text, &state.get())));
        Self {
            input: node_ref(),
            state,
            editor,
            cycle,
            config: signal(config),
            candidates,
            plan,
            pending: signal(false),
            info: signal(None),
            error: signal(None),
            live,
        }
    }

    fn watching(self) -> Option<usize> {
        self.info.with_untracked(|info| match info {
            Some(Details::Stats(stats)) => Some(stats.viewport),
            Some(Details::Waiting(id)) => Some(*id),
            _ => None,
        })
    }

    fn dismiss(self) {
        if self.watching().is_some() {
            self.pending.set(false);
            if let Err(e) = axial_management::send(io::stdout().lock(), &PanelRequest::StopStats) {
                self.error.set(Some(e.to_string()));
            }
        }
        self.info.set(None);
    }

    fn changed(self) {
        self.error.set(None);
        self.dismiss();
        self.editor.with(|e| {
            self.input
                .set_text(&e.line.text, (e.line.anchor, e.line.cursor))
        });
    }

    // Native selection, paste and IME edits enter through the same editor as keyboard input.
    fn read_input(self) -> bool {
        let Some(id) = self.input.get() else {
            return false;
        };
        let Some(line) = with_doc(|doc| {
            let e = doc.get(id)?.edit()?;
            e.preedit.is_none().then(|| Line {
                text: e.text.clone(),
                cursor: e.focus,
                anchor: e.anchor,
            })
        }) else {
            return false;
        };
        if self.editor.with(|e| e.line != line) {
            self.cycle.set(None);
            self.error.set(None);
            self.editor.update(|e| {
                if e.line.text != line.text {
                    self.dismiss();
                    e.replace(0..e.line.text.len(), &line.text)
                }
                e.line = line;
            });
        }
        true
    }

    fn pick(self, click: Option<usize>, backwards: bool, highlight: bool) {
        let items = self.candidates.get();
        let n = items.len();
        if n == 0 || self.pending.get() {
            return;
        }
        let (base, index) = match self.cycle.get() {
            Some(choice) => (
                choice.base,
                (choice.index + if backwards { n - 1 } else { 1 }) % n,
            ),
            None => (
                self.editor.with(|e| e.line.clone()),
                if backwards { n - 1 } else { 0 },
            ),
        };
        let i = click.unwrap_or(index);
        if highlight {
            self.cycle.set(Some(Choice {
                base,
                index: i,
                highlight,
            }));
            return;
        }
        let item = &items[i];
        let mut reference = item.reference.clone();
        if click.is_some() && item.id != 0 && item.range.end == base.text.len() {
            reference.push(' ')
        }
        self.cycle.set((click.is_none() && n > 1).then(|| Choice {
            base: base.clone(),
            index: i,
            highlight,
        }));
        self.editor.update(|e| {
            e.line = base;
            e.replace(item.range.clone(), &reference);
        });
        self.changed();
        self.input.focus();
    }

    fn apply(self) {
        let plan = match self.plan.get() {
            Ok(plan) => plan,
            Err(reason) => return self.error.set(Some(reason)),
        };
        if !self.live {
            return;
        }
        if let axial_management::PlanKind::Session(axial_management::SessionCommand::Stats(id)) =
            plan.kind
            && self.watching() != Some(id)
        {
            self.cycle.set(None);
            self.info.set(Some(Details::Waiting(id)));
        }
        self.send(PanelRequest::Execute(Execution {
            revision: plan.revision,
            command: self.editor.with(|e| e.line.text.clone()),
            history_limit: self.config.with(|c| c.history_limit),
        }));
    }

    fn send(self, request: PanelRequest) {
        match axial_management::send(io::stdout().lock(), &request) {
            Ok(()) => self.pending.set(true),
            Err(err) => self.error.set(Some(err.to_string())),
        }
    }

    fn cancel(self) {
        if self.highlight().is_some() {
            self.cycle.set(None);
        } else if self.info.get_untracked().is_some() {
            self.dismiss();
            self.input.focus();
        } else if self.live {
            // Wait for the owner to release the Seat before restoring focus.
            self.send(PanelRequest::Cancel);
        } else {
            quit();
        }
    }

    fn highlight(self) -> Option<usize> {
        self.cycle
            .with(|choice| choice.as_ref().filter(|c| c.highlight).map(|c| c.index))
    }

    fn key(self, event: &KeyboardEvent) {
        if !self.read_input() {
            return;
        }
        let mods = event.modifiers;
        let action = self.config.with(|c| action(c, &event.key, mods));
        event.prevent_default();
        if self.pending.get() {
            return;
        }
        if matches!(action, Some(Action::Apply | Action::Next))
            && let Some(index) = self.highlight()
        {
            return self.pick(Some(index), false, false);
        }
        match action {
            Some(Action::Cancel) => return self.cancel(),
            Some(Action::Apply) => return self.apply(),
            Some(Action::Older | Action::Newer)
                if self.info.get().is_none()
                    && !self.candidates.with(Vec::is_empty)
                    && (self.cycle.with(Option::is_some)
                        || !self
                            .editor
                            .with(|e| e.use_history(action == Some(Action::Older)))) =>
            {
                return self.pick(None, action == Some(Action::Older), true);
            }
            Some(Action::Next | Action::Previous) => {
                return self.pick(None, action == Some(Action::Previous), false);
            }
            Some(Action::Copy | Action::Cut) => {
                let line = self.editor.with(|e| e.line.clone());
                let range = line.selection();
                if range.is_empty() {
                    return;
                }
                set_clipboard(ClipboardKind::Clipboard, &line.text[range.clone()]);
                if action == Some(Action::Copy) {
                    return;
                }
                self.editor.update(|e| e.replace(range, ""));
            }
            Some(Action::Paste) => {
                return with_doc(|doc| {
                    doc.request(PlatformRequest::Paste(ClipboardKind::Clipboard))
                });
            }
            None if mods.alt
                || mods.ctrl
                || mods.logo
                || event.text.as_deref().is_none_or(str::is_empty) =>
            {
                return;
            }
            _ => self
                .editor
                .update(|e| e.edit(action, event.text.as_deref(), mods.shift, mods.ctrl)),
        }
        self.cycle.set(None);
        self.changed()
    }
}
