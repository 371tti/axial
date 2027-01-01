use super::*;
use anti_webui::core::tree::NodeId;
use anti_webui_md3e::{components::TextFieldStyle, typography::TextStyle};

const CORNER: f32 = 12.;

// The text layout only wraps at Unicode break opportunities. Keep long
// portal IDs and key names readable without changing the underlying value.
pub(super) fn wrap_label(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut run = 0;
    for c in value.chars() {
        if c.is_whitespace() {
            run = 0;
        } else {
            if run >= 14 && (c.is_ascii_graphic() || c.is_alphanumeric()) {
                text.push('\u{200b}');
                run = 0;
            }
            run += 1;
        }
        text.push(c);
    }
    text
}

pub(super) fn feedback(message: String) -> Div {
    if message.is_empty() {
        return div().hidden();
    }
    div()
        .flex_none()
        .text_size(14_f32)
        .dyn_style(|s| s.text_color(color_scheme().error))
        .child(wrap_label(&message))
}

pub(super) fn keycaps(chord: &str) -> Div {
    if chord.is_empty() {
        return caption("Not set");
    }
    let mut keys = wrap(5.).max_w(pct(100.)).text_size(14_f32);
    for (i, part) in chord.split('+').enumerate() {
        if i > 0 {
            keys = keys.child(caption("+"));
        }
        keys = keys.child(
            row()
                .min_h(28.)
                .max_w(pct(100.))
                .px(9_f32)
                .rounded(7_f32)
                .dyn_style(|s| s.bg(color_scheme().surface_container_highest))
                .child(wrap_label(part.trim())),
        );
    }
    keys
}

fn chord(keys: &[u32], modifier: Option<String>) -> Result<String, String> {
    let main = modifier
        .as_deref()
        .map(axial_config::keys::ModKey::parse)
        .transpose()?;
    let mut parts = vec![];
    for &key in keys {
        let name = match main {
            Some(m) => m.recorded_key(key),
            None => axial_management::keys::key_name(key),
        }
        .ok_or_else(|| format!("Unknown key {key}."))?;
        if !parts.contains(&name) {
            parts.push(name);
        }
    }
    Ok(parts.join("+"))
}

enum Recording {
    Held(Instant, Vec<u32>),
    Finished(Result<Vec<u32>, String>),
}

pub(super) fn shortcut(
    read: impl Fn() -> String + 'static,
    field: impl Fn() -> Div + 'static,
    modifier: impl Fn() -> Option<String> + 'static,
    pending: Signal<bool>,
    message: Signal<String>,
    apply: impl Fn(String) -> Result<(), String> + 'static,
) -> Div {
    use anti_webui_md3e::components::tooltip;
    let manual = signal(false);
    let until = signal(None);
    let held = signal(String::new());
    let seconds = preview::countdown(move || until.get());
    let received = ui_channel(move |event| match event {
        Recording::Held(deadline, keys) => {
            held.set(chord(&keys, modifier()).unwrap_or_else(|error| error));
            until.set_if_changed(Some(deadline));
        }
        Recording::Finished(result) => {
            pending.set(false);
            until.set(None);
            let update = result.and_then(|keys| {
                if keys.is_empty() || keys == [1] {
                    return Ok(());
                }
                apply(chord(&keys, modifier())?)
            });
            if let Err(error) = update {
                message.set(error);
            }
        }
    });
    let current = memo(read);
    div()
        .flex_none()
        .w(340.)
        .max_w(pct(100.))
        .min_h(40.)
        .justify_center()
        .child(dyn_view(move || {
            if until.get().is_some() {
                return wrap(12.)
                    .justify_end()
                    .min_h(40.)
                    .dyn_style(|s| s.text_color(color_scheme().primary))
                    .child(dyn_view(move || {
                        let pressed = held.get();
                        if pressed.is_empty() {
                            div().child("Press keys")
                        } else {
                            keycaps(&pressed)
                        }
                    }))
                    .child(text(move || format!("Esc to cancel · {}s", seconds.get())));
            }
            if manual.get() {
                let input = field().flex_1().min_w(0.).into_view();
                let editor = field_editor(input);
                request_frame(move |_| {
                    if manual.is_alive() && manual.get_untracked() {
                        with_doc(|doc| doc.pending_focus = Some(Some(editor)));
                    }
                });
                return row().gap(8_f32).child(input).child(tooltip(
                    icon_button(icons::CHECK).on_click(move |_| manual.set(false)),
                    "Show keys",
                ));
            }
            let sender = received.clone();
            let record = styled_button(
                "Record",
                ButtonStyle::tonal()
                    .icon(icons::KEYBOARD)
                    .disabled_when(move || pending.get()),
            )
            .on_click(move |_| {
                pending.set(true);
                let sender = sender.clone();
                std::thread::spawn(move || {
                    let result =
                        preview::record(|until, keys| sender.send(Recording::Held(until, keys)));
                    sender.send(Recording::Finished(result.map_err(|e| e.to_string())));
                });
            });
            wrap(8.)
                .justify_end()
                .child(dyn_view(move || keycaps(&current.get())))
                .child(
                    row()
                        .gap(8_f32)
                        .child(tooltip(
                            icon_button(icons::EDIT).on_click(move |_| manual.set(true)),
                            "Type a shortcut",
                        ))
                        .child(record),
                )
        }))
}

pub(super) fn shortcut_field(
    key: Signal<String>,
    placeholder: &'static str,
    modifier: impl Fn() -> String + 'static,
    pending: Signal<bool>,
    message: Signal<String>,
) -> Div {
    shortcut(
        move || key.get(),
        move || {
            text_field(
                key,
                TextFieldStyle::new()
                    .label("Shortcut")
                    .placeholder(placeholder),
            )
        },
        move || Some(modifier()),
        pending,
        message,
        move |value| {
            key.set(value);
            message.set(String::new());
            Ok(())
        },
    )
}

// Dialogs use MD3E's floating labels, leading icons and submit handling.
pub(super) fn text_field(value: Signal<String>, style: TextFieldStyle) -> Div {
    anti_webui_md3e::components::text_field(value, style)
        .rounded(CORNER)
        .overflow_hidden()
        .sheet(|| {
            Rc::new(
                Sheet::default().hover(|s| s.outline(1_f32).outline_color(color_scheme().outline)),
            )
        })
}

// XKB search needs focus on the editor, independent of MD3E's label and icon wrappers.
pub(super) fn field_editor(field: View) -> NodeId {
    with_doc(|doc| {
        let mut nodes = vec![field.0];
        while let Some(id) = nodes.pop() {
            let node = doc
                .get(id)
                .expect("mounted text field descendants must exist in the UI document");
            if node.is_edit() {
                return id;
            }
            nodes.extend_from_slice(&node.children);
        }
        unreachable!("an MD3E text field must contain a focusable editor node");
    })
}

pub(super) fn entry(
    draft: Draft,
    placeholder: Option<&'static str>,
    read: impl Fn(&Preferences) -> String + 'static,
    edit: impl Fn(&mut Preferences, &str) -> Result<(), String> + 'static,
) -> Div {
    bound_entry(
        draft.message,
        placeholder,
        move || read(&draft.get()),
        move |text| draft.try_change(|p| edit(p, text)),
    )
}

// Keep incomplete edits local until Enter or blur.
pub(super) fn bound_entry(
    message: Signal<String>,
    placeholder: Option<&'static str>,
    read: impl Fn() -> String + 'static,
    commit: impl Fn(&str) -> Result<(), String> + 'static,
) -> Div {
    let current = memo(read);
    let value = signal(String::new());
    let rejected = signal(false);
    effect(move || {
        value.set_if_changed(current.get());
        rejected.set_if_changed(false);
    });
    let finish = move |editing| {
        let text = value.get_untracked();
        if text != current.get() {
            if let Err(error) = commit(text.trim()) {
                message.set(error);
                if editing {
                    // Keep the rejected text available for correction until blur or Escape.
                    rejected.set(true);
                    return;
                }
            }
            rejected.set(false);
            value.set(current.get());
        }
    };
    let finish = Rc::new(finish);
    let submit = finish.clone();
    // A single-line editor centers its line in the content box. The inset
    // outline leaves the text at the same 16px start as a filled dialog field.
    let field = TextStyle::BODY_MEDIUM
        .apply(text_input())
        .value(value)
        .placeholder(placeholder.unwrap_or_default())
        .w_full()
        .h(44.)
        .px(16_f32)
        .rounded(CORNER)
        .cursor(CursorIcon::Text)
        .outline(2_f32)
        .outline_offset(-2_f32)
        .transition_of(
            [Prop::Background, Prop::OutlineColor],
            Transition::ms(120).ease_out(),
        )
        .sheet(move || {
            let c = color_scheme();
            let bg = c.surface_container_high;
            let error = rejected.get();
            let accent = if error { c.error } else { c.primary };
            Rc::new(
                Sheet::new(|s| {
                    s.bg(bg)
                        .text_color(c.on_surface)
                        .caret_color(accent)
                        .selection_color(c.primary.with_alpha(0.4))
                        .outline_color(if error { c.error } else { Color::TRANSPARENT })
                })
                .hover(|s| s.bg(bg.mix(c.on_surface, 0.08)))
                .focus(|s| s.bg(bg).outline_color(accent)),
            )
        })
        .on_input(move |_| rejected.set_if_changed(false))
        .on_submit(move |_| submit(true))
        .on_focus_change(move |focused| {
            if !focused {
                finish(false);
            }
        })
        .on_key_down(move |e| {
            if e.key == Key::Named(NamedKey::Escape) {
                e.prevent_default();
                rejected.set(false);
                value.set(current.get());
            }
        });
    div().flex_none().w(112.).child(field)
}
