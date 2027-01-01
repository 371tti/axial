//! A portal request only proposes key combinations. The user chooses every
//! seat explicitly, and the settings editor can change or revoke the grant.
use super::{input::feedback, *};
use anti_webui_md3e::components::dialog;
use axial_config::bindings::{GlobalShortcut, Keymap, ShortcutAction, ShortcutPrompt};
use std::cell::Cell;
use xkbcommon::xkb;

// XDG uses XKB symbols, while Axial binds physical keys. Leave ambiguous or
// unsupported suggestions blank rather than guessing a different key.
fn suggestion(map: &xkb::Keymap, trigger: &str) -> Option<String> {
    let mut parts = trigger.split('+');
    let symbol = xkb::keysym_from_name(parts.next_back()?, xkb::KEYSYM_CASE_INSENSITIVE);
    if symbol.raw() == 0 {
        return None;
    }
    let mut chord = Vec::new();
    for modifier in parts {
        chord.push(match modifier {
            "CTRL" => "Ctrl",
            "ALT" => "Alt",
            "SHIFT" => "Shift",
            "LOGO" => "Super",
            _ => return None,
        });
    }
    let mut keys = vec![];
    map.key_for_each(|map, key| {
        if map.key_get_syms_by_level(key, 0, 0).contains(&symbol)
            && let Some(code) = key.raw().checked_sub(8)
            && let Some(name) = axial_management::keys::key_name(code)
        {
            keys.push(name);
        }
    });
    let [key] = keys.as_slice() else { return None };
    chord.push(key);
    Some(chord.join("+"))
}

#[derive(Clone)]
struct Assignment {
    grant: GlobalShortcut,
    trigger: Signal<String>,
    seats: Signal<Vec<String>>,
    recording: Signal<bool>,
}

impl Assignment {
    fn new(grant: GlobalShortcut) -> Self {
        Self {
            trigger: signal(grant.trigger.clone()),
            seats: signal(grant.seats.clone()),
            recording: signal(false),
            grant,
        }
    }

    fn read(&self) -> GlobalShortcut {
        GlobalShortcut {
            trigger: self.trigger.get().trim().to_owned(),
            seats: self.seats.get(),
            ..self.grant.clone()
        }
    }

    fn editor(
        &self,
        available: &[String],
        modifier: String,
        message: Signal<String>,
        review: Memo<Review>,
        index: usize,
    ) -> Div {
        let selected = self.seats;
        let mut names = available.to_vec();
        for name in &self.grant.seats {
            if !available.contains(name) {
                names.push(name.clone());
            }
        }
        let labels = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut label = seat_label(name);
                if !available.contains(name) {
                    label.push_str(" · Offline");
                }
                (i, label)
            })
            .collect::<Vec<_>>();
        let options = signal(names);
        let seats = group(
            labels,
            move |i| options.with(|names| selected.with(|s| s.contains(&names[i]))),
            move |i| {
                let name = options.with(|names| names[i].clone());
                selected.update(|seats| {
                    if seats.contains(&name) {
                        seats.retain(|s| s != &name);
                    } else {
                        seats.push(name);
                    }
                });
            },
        );
        let title = description(
            input::wrap_label(&self.grant.description),
            input::wrap_label(&self.grant.id),
        );
        let key = input::shortcut_field(
            self.trigger,
            "Ctrl+Shift+F8",
            move || modifier.clone(),
            self.recording,
            message,
        );
        column(12.)
            .child(wrap(12.).child(title).child(key))
            .child(
                wrap(12.)
                    .child(caption("Allow on"))
                    .child(seats.max_w(pct(100.)).overflow_x_scroll()),
            )
            .child(dyn_view(move || {
                feedback(review.with(|r| r.errors[index].clone()))
            }))
    }
}

fn seat_label(name: &str) -> String {
    match name.strip_prefix("virtual:") {
        Some(owner) => format!("Virtual · {owner}"),
        None => name.to_owned(),
    }
}

#[derive(PartialEq)]
struct Review {
    grants: Vec<GlobalShortcut>,
    selected: usize,
    revoked: usize,
    recording: bool,
    errors: Vec<String>,
}

impl Review {
    fn invalid(&self) -> bool {
        self.recording || self.errors.iter().any(|e| !e.is_empty())
    }
}

// Retain unrelated grants first so any conflict is reported on the edited
// row. Deselected actions don't reserve a key or prevent other approvals.
fn review(original: &axial_config::Shortcuts, rows: &[Assignment]) -> Memo<Review> {
    let mut base = original.clone();
    let mut saved = std::mem::take(&mut base.global);
    saved.retain(|g| {
        !rows
            .iter()
            .any(|r| r.grant.app == g.app && r.grant.id == g.id)
    });
    let map = Keymap::new(base);
    let rows = rows.to_vec();
    memo(move || {
        let mut grants = saved.clone();
        let mut selected = Vec::new();
        let mut revoked = 0;
        for (i, row) in rows.iter().enumerate() {
            if row.seats.with(Vec::is_empty) {
                revoked += usize::from(!row.grant.seats.is_empty());
            } else {
                selected.push(i);
                grants.push(row.read());
            }
        }
        let mut errors = vec![String::new(); rows.len()];
        match &map {
            Ok(map) => {
                let checks = map.global_chords(&grants).skip(saved.len());
                for (&index, result) in selected.iter().zip(checks) {
                    if let Err(error) = result
                        && !rows[index].recording.get()
                    {
                        errors[index] = error;
                    }
                }
            }
            Err(error) => errors.fill(error.clone()),
        }
        Review {
            grants,
            selected: selected.len(),
            revoked,
            recording: rows.iter().any(|row| row.recording.get()),
            errors,
        }
    })
}

pub fn global_shortcuts(
    prompt: ShortcutPrompt,
    original: Preferences,
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
) -> Result<bool, Box<dyn std::error::Error>> {
    register_fonts()?;
    let saved = Rc::new(Cell::new(false));
    let accepted = saved.clone();
    let height = match prompt.actions.len() {
        0 | 1 => 378,
        2 => 520,
        _ => 660,
    };
    App::new()
        .app_id("axial-shortcuts")
        .title("Global shortcuts · Axial")
        .size(720, height)
        .run(move || chooser(prompt, original, edit, accepted))?;
    Ok(saved.get())
}

fn chooser(
    prompt: ShortcutPrompt,
    original: Preferences,
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
    accepted: Rc<Cell<bool>>,
) -> Div {
    let palette = axial_config::appearance::Appearance::fixed(original.accent)
        .palette()
        .unwrap_or_default();
    crate::theme::follow(move || palette);
    let message = signal(String::new());
    let kb = &original.keyboard;
    let map = xkb::Keymap::new_from_names(
        &xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
        "",
        &kb.model,
        &kb.layout,
        &kb.variant,
        Some(kb.options.clone()),
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    );
    let mut assignments = Vec::new();
    for ShortcutAction {
        id,
        description,
        preferred,
    } in prompt.actions
    {
        let saved = original
            .shortcuts
            .global
            .iter()
            .find(|g| g.app == prompt.app && g.id == id);
        let trigger = saved
            .map(|g| g.trigger.clone())
            .or_else(|| suggestion(map.as_ref()?, preferred.as_deref()?))
            .unwrap_or_default();
        assignments.push(Assignment::new(GlobalShortcut {
            app: prompt.app.clone(),
            id,
            description,
            trigger,
            seats: saved.map(|g| g.seats.clone()).unwrap_or_default(),
        }));
    }
    let review = review(&original.shortcuts, &assignments);
    let total = assignments.len();
    let mut body = column(10.);
    for (i, assignment) in assignments.iter().enumerate() {
        body = body.child(card().py(14_f32).child(assignment.editor(
            &prompt.seats,
            original.shortcuts.modifier.clone(),
            message,
            review,
            i,
        )));
    }
    let save = move || {
        let mut next = original.clone();
        next.shortcuts.global = review.with(|r| r.grants.clone());
        edit(Some((original.clone(), next))).map(|_| ())
    };
    let label = move || {
        review.with(|r| {
            match (r.selected, r.revoked) {
                (0, 0) => "Deny all",
                (0, _) => "Revoke all",
                (_, 0) => "Allow selected",
                _ => "Save changes",
            }
            .to_owned()
        })
    };
    let confirm = styled_button(
        label,
        ButtonStyle::filled().disabled_when(move || review.with(Review::invalid)),
    )
    .on_click(move |_| match save() {
        Ok(()) => {
            accepted.set(true);
            close_window();
        }
        Err(e) => message.set(e),
    });
    let status = div()
        .flex_1()
        .min_w(125.)
        .text_size(14_f32)
        .dyn_style(move |s| {
            s.text_color(if review.with(|r| !r.recording && r.invalid()) {
                color_scheme().error
            } else {
                color_scheme().on_surface_variant
            })
        })
        .child(text(move || {
            review.with(|r| {
                if r.recording {
                    return "Release a key to finish".into();
                }
                if let Some(i) = r.errors.iter().position(|e| !e.is_empty()) {
                    return format!("Check shortcut {} of {total}", i + 1);
                }
                let mut summary = format!("{} of {total} selected", r.selected);
                if r.revoked > 0 {
                    summary.push_str(&format!(" · {} to revoke", r.revoked));
                }
                summary
            })
        }));
    let buttons = wrap(8.).flex_none().justify_end().child(status).child(
        row()
            .gap(8_f32)
            .child(text_button("Cancel").on_click(|_| close_window()))
            .child(confirm),
    );
    let title = column(6.).flex_none()
        .child(div().text_size(23_f32).child("Allow global shortcuts?"))
        .child(div().dyn_style(|s| s.text_color(color_scheme().primary)).child(input::wrap_label(&prompt.app)))
        .child(caption("Shortcuts work while other apps have focus. Select the seats that can use each action."));
    column(16.)
        .size_full()
        .p(24_f32)
        .font_family(FONT_FAMILY)
        .text_size(15_f32)
        .dyn_style(|s| {
            s.bg(color_scheme().surface)
                .text_color(color_scheme().on_surface)
        })
        .child(title)
        .child(scroll(body))
        .child(dyn_view(move || feedback(message.get())))
        .child(buttons)
}

pub(super) fn section(draft: Draft, height: Signal<f32>) -> Div {
    let selected = signal(None::<GlobalShortcut>);
    let rules = memo(move || draft.get().shortcuts.global.clone());
    let list = dyn_view(move || {
        let mut grants = rules.get();
        if grants.is_empty() {
            return card().child(
                description(
                    "No global shortcuts allowed",
                    "When an app requests a shortcut, you can choose which seats may use it.",
                )
                .flex_none(),
            );
        }
        grants.sort_by(|a, b| a.app.cmp(&b.app));
        let mut list = column(16.);
        for app in grants.chunk_by(|a, b| a.app == b.app) {
            let mut actions = rows();
            for grant in app {
                let seats = grant
                    .seats
                    .iter()
                    .map(|s| seat_label(s))
                    .collect::<Vec<_>>()
                    .join(", ");
                let action = grant.clone();
                actions = actions.child(
                    field_row()
                        .child(description(
                            input::wrap_label(&grant.description),
                            input::wrap_label(&format!("Allowed on {seats}")),
                        ))
                        .child(input::keycaps(&grant.trigger))
                        .child(
                            styled_button("Edit", ButtonStyle::tonal().icon(icons::EDIT))
                                .on_click(move |_| selected.set(Some(action.clone()))),
                        ),
                );
            }
            list = list.child(
                column(8.)
                    .child(div().pl(INSET).child(input::wrap_label(&app[0].app)))
                    .child(actions),
            );
        }
        list
    });
    let editor = dialog(
        move || selected.get().is_some(),
        move || selected.set(None),
        move || {
            let grant = selected
                .get_untracked()
                .expect("the global shortcut dialog opens only for a selected grant");
            let session = preview::inspect(draft);
            div().child(dyn_view(move || {
                let Some(result) = session.get() else {
                    return dialog_body(height).child("Checking connected seats…");
                };
                let (seats, warning) = match result {
                    Ok(Some(active)) => (active.virtual_seats, String::new()),
                    Ok(None) => (
                        vec![],
                        "This configuration is not active. Only saved seats are available.".into(),
                    ),
                    Err(e) => (vec![], format!("Cannot list connected seats. {e}")),
                };
                edit_grant(draft, height, selected, grant.clone(), seats, warning)
            }))
        },
    );
    super::section(
        "Global shortcuts",
        column(12.)
            .child(
                caption("Allowed apps can use these shortcuts while another window has focus.")
                    .px(INSET),
            )
            .child(list)
            .child(editor),
    )
}

fn edit_grant(
    draft: Draft,
    height: Signal<f32>,
    selected: Signal<Option<GlobalShortcut>>,
    grant: GlobalShortcut,
    virtual_seats: Vec<String>,
    warning: String,
) -> Div {
    let p = draft.snapshot();
    let mut seats: Vec<_> = p.physical_seats.iter().map(|s| s.name.clone()).collect();
    seats.extend(virtual_seats);
    let editor = Assignment::new(grant.clone());
    let review = review(&p.shortcuts, std::slice::from_ref(&editor));
    let message = signal(String::new());
    let confirming = signal(false);
    let unchanged = memo({
        let editor = editor.clone();
        move || editor.read() == editor.grant
    });
    let save = Rc::new({
        let editor = editor.clone();
        let grant = grant.clone();
        move |revoke| {
            let result = draft.try_change(|p| {
                let grants = &mut p.shortcuts.global;
                let index = grants
                    .iter()
                    .position(|g| g == &grant)
                    .ok_or("This shortcut changed. Reopen the editor.")?;
                if revoke {
                    grants.remove(index);
                } else {
                    grants[index] = editor.read();
                }
                p.shortcuts.validate()
            });
            match result {
                Ok(()) => selected.set(None),
                Err(e) => message.set(e),
            }
        }
    });
    div().child(dyn_view(move || {
        let save = save.clone();
        if confirming.get() {
            let title = format!("Revoke {}?", input::wrap_label(&grant.description));
            let detail = format!("{} will lose access to this shortcut on every seat.", input::wrap_label(&grant.app));
            return dialog_body(height)
                .child(div().text_size(22_f32).child(title))
                .child(detail)
                .child(input::keycaps(&grant.trigger))
                .child(dyn_view(move || feedback(message.get())))
                .child(row()
                    .gap(8_f32)
                    .justify_end()
                    .child(text_button("Back").on_click(move |_| confirming.set(false)))
                    .child(styled_button("Revoke shortcut", ButtonStyle::filled())
                        .on_click(move |_| save(true))));
        }
        let disabled = move || unchanged.get() || review.with(|r| r.selected == 0 || r.invalid());
        let actions = wrap(8.)
            .child(text_button("Revoke")
                .dyn_style(|s| s.text_color(color_scheme().error))
                .on_click(move |_| confirming.set(true)))
            .child(div().flex_1())
            .child(text_button("Cancel").on_click(move |_| selected.set(None)))
            .child(styled_button("Save", ButtonStyle::filled().disabled_when(disabled))
                .on_click(move |_| save(false)));
        dialog_body(height)
            .child(div().text_size(22_f32).child("Edit global shortcut"))
            .child(div().dyn_style(|s| s.text_color(color_scheme().primary)).child(input::wrap_label(&grant.app)))
            .child(editor.editor(&seats, p.shortcuts.modifier.clone(), message, review, 0))
            .child(dyn_view(move || {
                if review.with(|r| r.selected == 0) {
                    return feedback("Select a seat or use Revoke to remove this shortcut.".into());
                }
                caption("Virtual seats use the connection name. Remote desktop gets a new name each time it connects.")
            }))
            .child(feedback(warning.clone()))
            .child(dyn_view(move || feedback(message.get())))
            .child(actions)
    }))
}

#[test]
fn review_replaces_only_requested_grants_and_checks_conflicts_on_selected_seats() {
    let (_, owner) = create_root(|| {
        let grant = |app: &str, id: &str, key: &str| GlobalShortcut {
            app: app.into(),
            id: id.into(),
            description: id.into(),
            trigger: key.into(),
            seats: vec!["seat0".into()],
        };
        let other = grant("music", "play", "Ctrl+F8");
        let old = grant("chat", "mute", "Ctrl+F9");
        let original = axial_config::Shortcuts {
            global: vec![old.clone(), other.clone()],
            ..Default::default()
        };
        let mute = Assignment::new(old.clone());
        let mut talk = grant("chat", "talk", "Control+F8");
        talk.seats.clear();
        let talk = Assignment::new(talk);
        let review = review(&original, &[mute.clone(), talk.clone()]);
        review.with(|r| {
            assert!(!r.invalid());
            assert_eq!(r.grants, [other.clone(), old]);
        });
        talk.seats.set(vec!["seat0".into()]);
        review.with(|r| {
            assert!(r.errors[0].is_empty());
            assert!(r.errors[1].contains("music"));
        });
        talk.seats.set(vec!["virtual:writer".into()]);
        mute.seats.set(vec![]);
        review.with(|r| {
            assert!(!r.invalid());
            assert_eq!((r.selected, r.revoked), (1, 1));
            assert_eq!(r.grants, [other, talk.read()]);
        });
    });
    owner.dispose();
}
