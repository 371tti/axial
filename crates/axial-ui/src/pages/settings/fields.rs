use super::*;

fn field(label: &'static str, hint: &'static str, reset: Div, input: Div) -> Div {
    let name = if hint.is_empty() {
        div().flex_1().min_w(164.).child(label)
    } else {
        description(label, hint)
    };
    field_row()
        .child(name)
        .child(wrap(12.).max_w(pct(100.)).child(reset).child(input))
}

fn shortcut(
    draft: Draft,
    label: &'static str,
    hint: &'static str,
    reset: Div,
    read: impl Fn() -> String + Copy + 'static,
    set: impl Fn(&mut Preferences, String) + Copy + 'static,
    modifier: impl Fn() -> Option<String> + 'static,
) -> Div {
    let error = signal(String::new());
    let apply = move |value: String| {
        draft.try_change(|p| {
            set(p, value);
            p.shortcuts.validate()
        })?;
        error.set_if_changed(String::new());
        Ok(())
    };
    let recording = signal(false);
    effect(move || {
        draft.get();
        error.set_if_changed(String::new());
    });
    let input = input::shortcut(
        read,
        move || bound_entry(error, None, read, move |text| apply(text.into())),
        modifier,
        recording,
        error,
        apply,
    );
    field(label, hint, reset, input).child(dyn_view(move || {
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
            shortcut(
                draft,
                $label,
                $hint,
                reset_fields!(draft, shortcuts.$key),
                move || draft.get().shortcuts.$key.clone(),
                |p, v| p.shortcuts.$key = v,
                move || Some(draft.get().shortcuts.modifier.clone()),
            )
        };
    }
    macro_rules! shader {
        ($key:ident, $label:literal, $hint:literal) => {{
            let input = entry(
                draft,
                Some("Built-in"),
                |p| {
                    p.shaders
                        .$key
                        .as_ref()
                        .map_or_else(String::new, |path| path.display().to_string())
                },
                |p, text| {
                    p.shaders.$key = (!text.is_empty()).then(|| text.into());
                    Ok(())
                },
            );
            field(
                $label,
                $hint,
                reset_fields!(draft, shaders.$key),
                input.w(FIELD_WIDTH),
            )
        }};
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
                shortcut(draft, "Mod", "Main modifier for window and viewport controls",
                    reset_fields!(draft, shortcuts.modifier),
                    move || draft.get().shortcuts.modifier.clone(),
                    |p, v| p.shortcuts.modifier = v, || None),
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
        _ => unreachable!("only shortcut and shader settings use the text field editor"),
    }
}
