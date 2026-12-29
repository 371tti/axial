//! A portal request only proposes key combinations. The user chooses every
//! seat explicitly, and the settings editor can change or revoke the grant.
use super::*;
use anti_webui_md3e::components::{TextFieldStyle, dialog};
use axial_config::bindings::{GlobalShortcut, ShortcutAction, ShortcutPrompt};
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

struct Assignment {
    grant: GlobalShortcut,
    trigger: Signal<String>,
    seats: Signal<Vec<String>>,
}

impl Assignment {
    fn new(grant: GlobalShortcut) -> Self {
        Self {
            trigger: signal(grant.trigger.clone()),
            seats: signal(grant.seats.clone()),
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

    fn editor(&self, mut available: Vec<String>, modifier: String, message: Signal<String>) -> Div {
        let selected = self.seats;
        for name in &self.grant.seats {
            if !available.contains(name) {
                available.push(name.clone());
            }
        }
        let labels: Vec<_> = available
            .iter()
            .enumerate()
            .map(|(i, name)| {
                (
                    i,
                    match name.strip_prefix("virtual:") {
                        Some(owner) => format!("Virtual · {owner}"),
                        None => name.clone(),
                    },
                )
            })
            .collect();
        let options = signal(available);
        let trigger = self.trigger;
        column(14.)
            .child(description(self.grant.description.clone(), self.grant.id.clone()).flex_none())
            .child(
                wrap(12.)
                    .child(
                        text_field(
                            self.trigger,
                            TextFieldStyle::new()
                                .label("Shortcut")
                                .placeholder("Ctrl+Shift+F8"),
                        )
                        .flex_1()
                        .min_w(196.),
                    )
                    .child(input::record_button(
                        move || Some(modifier.clone()),
                        message,
                        move |key| {
                            trigger.set(key);
                            message.set(String::new());
                            Ok(())
                        },
                    )),
            )
            .child(wrap(12.).child(caption("Allow on")).child(group(
                labels,
                move |i| selected.get().contains(&options.get()[i]),
                move |i| {
                    let name = options.get()[i].clone();
                    let mut seats = selected.get();
                    if seats.contains(&name) {
                        seats.retain(|s| s != &name);
                    } else {
                        seats.push(name);
                    }
                    selected.set(seats);
                },
            )))
    }
}

fn error_message(message: Signal<String>) -> Div {
    div()
        .flex_none()
        .text_size(14_f32)
        .dyn_style(|s| s.text_color(color_scheme().error))
        .child(text(move || message.get()))
}

pub fn global_shortcuts(
    prompt: ShortcutPrompt,
    original: Preferences,
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
) -> Result<bool, Box<dyn std::error::Error>> {
    register_fonts()?;
    let saved = Rc::new(Cell::new(false));
    let accepted = saved.clone();
    App::new()
        .app_id("axial-shortcuts")
        .title("Global shortcuts · Axial")
        .size(620, 600)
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
    let mut body = column(12.);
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
        let assignment = Assignment::new(GlobalShortcut {
            app: prompt.app.clone(),
            id,
            description,
            trigger,
            seats: saved.map(|g| g.seats.clone()).unwrap_or_default(),
        });
        body = body.child(card().child(assignment.editor(
            prompt.seats.clone(),
            original.shortcuts.modifier.clone(),
            message,
        )));
        assignments.push(assignment);
    }
    let save = move || {
        let mut next = original.clone();
        let grants = &mut next.shortcuts.global;
        grants.retain(|g| {
            !assignments
                .iter()
                .any(|a| a.grant.app == g.app && a.grant.id == g.id)
        });
        grants.extend(
            assignments
                .iter()
                .map(Assignment::read)
                .filter(|g| !g.seats.is_empty()),
        );
        next.shortcuts.validate()?;
        edit(Some((original.clone(), next))).map(|_| ())
    };
    let buttons = row()
        .flex_none()
        .gap(12_f32)
        .justify_end()
        .child(text_button("Cancel").on_click(|_| close_window()))
        .child(
            styled_button("Save choices", ButtonStyle::filled()).on_click(move |_| match save() {
                Ok(()) => {
                    accepted.set(true);
                    close_window();
                }
                Err(e) => message.set(e),
            }),
        );
    column(18.).size_full().p(24_f32).font_family(FONT_FAMILY).text_size(15_f32)
            .dyn_style(|s| s.bg(color_scheme().surface).text_color(color_scheme().on_surface))
            .child(div().flex_none().text_size(24_f32).child("Global shortcuts"))
            .child(column(6.).flex_none().child(prompt.app)
                    .child(caption("This app can use shortcuts while another window has focus. Select the seats that may use each shortcut. Leave all seats off to deny it.")))
            .child(scroll(body))
            .child(error_message(message))
        .child(buttons)
}

pub(super) fn section(draft: Draft, height: Signal<f32>) -> Div {
    let selected = signal(None::<GlobalShortcut>);
    let rules = memo(move || draft.get().shortcuts.global.clone());
    super::section("Global shortcuts", card()
        .child(caption("Apps request shortcuts through the desktop portal. Only selected seats can trigger them while another app has focus."))
        .child(dyn_view(move || {
            let rules = rules.get();
            if rules.is_empty() {
                return div().child("No shortcuts allowed");
            }
            let mut list = column(16.);
            for grant in rules {
                list = list.child(wrap(12.)
                    .child(description(grant.description.clone(), format!("{} · {}\n{} · {}", grant.app, grant.id, grant.trigger, grant.seats.join(", "))))
                    .child(text_button("Edit").on_click(move |_| selected.set(Some(grant.clone())))));
            }
            list
        }))
        .child(dialog(
            move || selected.get().is_some(),
            move || selected.set(None),
            move || {
                let grant = selected.get_untracked().expect("selected shortcut");
                let session = preview::inspect(draft);
                div().child(dyn_view(move || {
                    let Some(result) = session.get() else {
                        return dialog_body(height).child("Checking connected seats…");
                    };
                    let (seats, warning) = match result {
                        Ok(Some(active)) => (active.virtual_seats, String::new()),
                        Ok(None) => (vec![], "This configuration is not active. Only saved seats are available.".into()),
                        Err(e) => (vec![], format!("Cannot list connected seats. {e}")),
                    };
                    edit_grant(draft, height, selected, grant.clone(), seats, warning)
                }))
            },
        )))
}

fn edit_grant(
    draft: Draft,
    height: Signal<f32>,
    selected: Signal<Option<GlobalShortcut>>,
    grant: GlobalShortcut,
    virtual_seats: Vec<String>,
    warning: String,
) -> Div {
    let p = draft.values.get_untracked().expect("loaded settings");
    let mut seats: Vec<_> = p.physical_seats.iter().map(|s| s.name.clone()).collect();
    seats.extend(virtual_seats);
    let app = grant.app.clone();
    let editor = Assignment::new(grant.clone());
    let message = signal(warning);
    let fields = editor.editor(seats, p.shortcuts.modifier.clone(), message);
    let save = Rc::new(move |revoke| {
        let mut next = draft.get().shortcuts.clone();
        let Some(index) = next.global.iter().position(|g| g == &grant) else {
            message.set("This shortcut changed. Reopen the editor.".into());
            return;
        };
        if revoke {
            next.global.remove(index);
        } else {
            next.global[index] = editor.read();
        }
        if let Err(e) = next.validate() {
            message.set(e);
            return;
        }
        draft.change(|p| p.shortcuts = next);
        selected.set(None);
    });
    let revoke = save.clone();
    let actions = wrap(8.)
        .child(
            text_button("Revoke")
                .dyn_style(|s| s.text_color(color_scheme().error))
                .on_click(move |_| revoke(true)),
        )
        .child(div().flex_1())
        .child(text_button("Cancel").on_click(move |_| selected.set(None)))
        .child(styled_button("Save", ButtonStyle::filled()).on_click(move |_| save(false)));
    dialog_body(height)
        .child(div().text_size(22_f32).child("Global shortcut"))
        .child(div().child(app))
        .child(fields)
        .child(caption("Virtual seats match the connection name. Remote desktop uses a new name on each connection."))
        .child(error_message(message))
        .child(actions)
}
