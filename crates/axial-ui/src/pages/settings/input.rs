use super::*;
use anti_webui::core::tree::NodeId;
use anti_webui_md3e::{components::TextFieldStyle, typography::TextStyle};

const CORNER: f32 = 12.;

pub(super) fn record_button(
    modifier: impl Fn() -> Option<String> + 'static,
    message: Signal<String>,
    apply: impl Fn(String) -> Result<(), String> + 'static,
) -> Div {
    let busy = signal(false);
    let received = ui_channel(move |result: Result<Vec<u32>, String>| {
        busy.set(false);
        let update = result.and_then(|keys| {
            // An empty recording or Escape cancels without changing the field.
            if keys.is_empty() || keys == [1] {
                return Ok(());
            }
            let main = modifier()
                .as_deref()
                .map(axial_config::keys::ModKey::parse)
                .transpose()?;
            let mut parts = vec![];
            for key in keys {
                let name = match main {
                    Some(m) => m.recorded_key(key),
                    None => axial_management::keys::key_name(key),
                }
                .ok_or("Unknown key")?;
                if !parts.contains(&name) {
                    parts.push(name);
                }
            }
            apply(parts.join("+"))
        });
        if let Err(error) = update {
            message.set(error);
        }
    });
    div().flex_none().child(dyn_view(move || {
        if busy.get() {
            return div().child(caption("Press keys · Esc cancels"));
        }
        let sender = received.clone();
        styled_button("Record", ButtonStyle::tonal().icon(icons::KEYBOARD)).on_click(move |_| {
            busy.set(true);
            let sender = sender.clone();
            std::thread::spawn(move || sender.send(preview::record().map_err(|e| e.to_string())));
        })
    }))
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
            let node = doc.get(id).expect("mounted field");
            if node.is_edit() {
                return id;
            }
            nodes.extend_from_slice(&node.children);
        }
        unreachable!("a text field contains an editor");
    })
}

pub(super) fn entry(
    draft: Draft,
    placeholder: Option<&'static str>,
    read: impl Fn(&Preferences) -> String + 'static,
    commit: impl Fn(&str) -> Result<(), String> + 'static,
) -> Div {
    bound_entry(
        draft.message,
        placeholder,
        move || read(&draft.get()),
        commit,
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
