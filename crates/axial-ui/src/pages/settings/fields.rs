use super::*;

#[derive(Clone, Copy)]
enum Field {
    Mod,
    Shortcut,
    Shader,
}

fn field(
    draft: Draft,
    label: &'static str,
    hint: &'static str,
    field: Field,
    read: impl Fn(&Preferences) -> String + Copy + 'static,
    set: impl Fn(&mut Preferences, String) + Copy + 'static,
) -> Div {
    let name = if hint.is_empty() {
        div().flex_1().min_w(164.).child(label)
    } else {
        description(label, hint)
    };
    let reset = reset(
        draft,
        move |p, d| read(p) != read(d),
        move |p, d| set(p, read(d)),
    );
    let controls = wrap(12.).max_w(pct(100.)).child(reset);
    let row = field_row().child(name);
    if matches!(field, Field::Shader) {
        let input = entry(draft, Some("Built-in"), read, move |text| {
            draft.change(|p| set(p, text.into()));
            Ok(())
        });
        return row.child(controls.child(input.w(FIELD_WIDTH)));
    }
    let error = signal(String::new());
    let apply = move |value: String| {
        let mut next = (*draft.get()).clone();
        set(&mut next, value);
        next.shortcuts.validate()?;
        error.set_if_changed(String::new());
        draft.change(|p| p.shortcuts = next.shortcuts);
        Ok(())
    };
    let read = move || read(&draft.get());
    let recording = signal(false);
    effect(move || {
        draft.values.with(|_| ());
        error.set_if_changed(String::new());
    });
    let input = input::shortcut(
        read,
        move || bound_entry(error, None, read, move |text| apply(text.into())),
        move || matches!(field, Field::Shortcut).then(|| draft.get().shortcuts.modifier.clone()),
        recording,
        error,
        apply,
    );
    row.child(controls.child(input)).child(dyn_view(move || {
        if recording.get() {
            div().hidden()
        } else {
            input::feedback(error.get()).w_full()
        }
    }))
}

pub(super) fn section(draft: Draft, page: Page, height: Signal<f32>) -> Div {
    macro_rules! key {
        ($key:ident, $label:literal, $hint:literal) => {
            field(
                draft,
                $label,
                $hint,
                Field::Shortcut,
                |p| p.shortcuts.$key.clone(),
                |p, v| p.shortcuts.$key = v,
            )
        };
    }
    macro_rules! shader {
        ($key:ident, $label:literal, $hint:literal) => {
            field(
                draft,
                $label,
                $hint,
                Field::Shader,
                |p| {
                    p.shaders
                        .$key
                        .as_ref()
                        .map_or_else(String::new, |path| path.display().to_string())
                },
                |p, v| p.shaders.$key = (!v.is_empty()).then(|| v.into()),
            )
        };
    }
    match page {
        Page::Shaders => column(12.)
            .child(heading("Custom borders and grid"))
            .child(caption("Use a trusted .slang file with an absolute path or a path relative to config.yaml. Custom shaders require slangc. Leave a field blank to use the built-in effect.").px(INSET))
            .child(rows().children([
                shader!(window_border, "Window border", "Both focus states and the transition between them"),
                shader!(viewport_border, "Viewport border", "Your viewport and others shown when zoomed out"),
                shader!(grid, "Grid", "Shown while you hold Mod"),
            ])),
        Page::Shortcuts => column(24.)
            .child(super::global::section(draft, height))
            .child(super::section("General", rows().children([
                field(draft, "Mod", "Main modifier for window and viewport controls", Field::Mod,
                    |p| p.shortcuts.modifier.clone(), |p, v| p.shortcuts.modifier = v),
                key!(terminal, "Open terminal", "Launch the terminal set in Applications"),
                key!(next_seat, "Next seat", "Switch a shared keyboard to its next seat"),
            ])))
            .child(super::section("Window actions", rows().children([
                key!(resize_full, "Fill viewport", "Match the viewport grid"),
                key!(minimize, "Minimize", "Hide the focused window"),
                key!(restore, "Restore", "Show last hidden window"),
                key!(close, "Close", "Ask the window to close"),
                key!(force_close, "Force close", "Hold 5 seconds to quit"),
            ])))
            .child(super::section("Viewport", rows().children([
                key!(reset_view, "Reset view", "Restore the default position and zoom"),
                key!(zoom_in, "Zoom in", ""),
                key!(zoom_out, "Zoom out", ""),
            ])).child(caption("Both zoom shortcuts must include Mod. Release Mod to return to normal size.").px(INSET)))
            .child(super::section("Direction keys", rows().children([
                key!(left, "Left", ""),
                key!(right, "Right", ""),
                key!(up, "Up", ""),
                key!(down, "Down", ""),
            ])))
            .child(column(12.)
                .child(heading("Directional controls"))
                .child(caption("Enter the modifiers to hold with a direction key. Pan, carry and resize also work with mouse movement.").px(INSET))
                .child(rows().children([
                    key!(pan, "Pan", "Move the viewport by one cell"),
                    key!(pan_boundary, "Pan to edge", "Move the viewport to the next boundary"),
                    key!(carry, "Carry", "Move the viewport and focused window together"),
                    key!(swap, "Swap", "Approach, swap or align windows"),
                    key!(resize, "Resize", "Resize by one cell"),
                    key!(resize_boundary, "Resize to edge", "Resize to the next boundary"),
                    key!(focus, "Move focus", "Focus a window in the chosen direction"),
                    key!(focus_visible, "Focus visible windows", "Skip fully obscured windows"),
                ])))
            .child(super::section("Mouse", rows().children([
                key!(carry_resize, "Carry and resize", "Move and resize a window together"),
                key!(zoom, "Wheel zoom", "Hold while scrolling to zoom"),
            ]))),
        _ => unreachable!("text settings page"),
    }
}
