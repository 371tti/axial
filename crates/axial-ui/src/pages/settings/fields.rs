use super::*;
use serde::{Serialize, de::DeserializeOwned};

// Text is literal for single settings. Command vectors and binding maps keep
// their structure (including spaces in arguments and trailing spaces in WMC).
fn field<T: Serialize + DeserializeOwned + PartialEq + Clone + 'static>(
    draft: Draft,
    label: &'static str,
    hint: &'static str,
    read: impl Fn(&Preferences) -> &T + Copy + 'static,
    set: impl Fn(&mut Preferences, T) + Copy + 'static,
) -> Div {
    use serde_json::Value;
    let json = move |p: &Preferences| serde_json::to_value(read(p)).expect("serializable setting");
    let structured = matches!(
        json(&draft.defaults.get_untracked()),
        Value::Array(_) | Value::Object(_)
    );
    let input = entry(
        draft,
        move |p| match json(p) {
            Value::String(s) => s,
            Value::Null => String::new(),
            v => v.to_string(),
        },
        move |text| {
            let parsed = if structured {
                serde_json::from_str(text)
            } else if text.is_empty() && matches!(json(&draft.defaults.get()), Value::Null) {
                serde_json::from_value(Value::Null)
            } else {
                serde_json::from_value(Value::String(text.into()))
            }
            .map_err(|e| format!("{label} — {e}"))?;
            draft.change(|p| set(p, parsed));
            Ok(())
        },
    )
    .w(if structured { 380. } else { 224. });
    let reset = reset(
        draft,
        move |p, d| read(p) != read(d),
        move |p, d| set(p, read(d).clone()),
    );
    let title = row().gap(4_f32).child(label).child(reset);
    let caption = div()
        .flex()
        .flex_col()
        .gap(2_f32)
        .flex_1()
        .min_w(160.)
        .child(title)
        .child(
            div()
                .text_size(13_f32)
                .text_color(anti_webui_md3e::color_scheme().on_surface_variant)
                .child(hint),
        );
    if structured {
        div()
            .flex()
            .flex_col()
            .gap(12_f32)
            .child(caption)
            .child(input.w_full())
    } else {
        row().flex_wrap().gap(12_f32).child(caption).child(input)
    }
}

pub(super) fn section(c: ColorScheme, draft: Draft, page: Page) -> Div {
    let mut list = div().flex().flex_col().gap(3_f32);
    macro_rules! item {
        ($label:literal, $hint:literal, $($part:ident).+) => {
            list = list.child(div().flex_none().bg(c.surface_container).rounded(12_f32).px(18_f32).py(14_f32)
                .child(field(draft,$label,$hint,|p| &p.$($part).+,|p,v| p.$($part).+ = v)));
        };
    }
    let heading = |title| div().mt(18_f32).mb(9_f32).child(caption(c, title));
    match page {
        Page::Keyboard => {
            item!("Layout", "XKB layout, e.g. jp or us", keyboard.layout);
            item!(
                "Model",
                "Physical keyboard, e.g. jp106 or pc105",
                keyboard.model
            );
            item!(
                "Variant",
                "Leave empty for the layout default",
                keyboard.variant
            );
            item!("Options", "XKB options, e.g. ctrl:nocaps", keyboard.options);
        }
        Page::Programs => {
            item!(
                "Terminal",
                "Executable and arguments as a JSON array",
                terminal
            );
            item!(
                "Screenshot editor",
                "Receives PNG on stdin. Use [] to save directly.",
                shortcuts.screenshot_editor
            );
            item!(
                "Launch and media keys",
                "JSON object. Bind a key to an argument array, a media action or null.",
                shortcuts.commands
            );
            item!(
                "Command palette",
                "JSON object. Preserve trailing spaces in the initial commands.",
                shortcuts.wmc
            );
        }
        Page::Shaders => {
            list = list.child(
                div().text_size(14_f32).text_color(c.on_surface_variant).px(8_f32).mb(12_f32)
                    .child("Choose a trusted .slang file relative to config.yaml or use an absolute path. Leave a field empty for the built-in effect. Custom shaders require slangc."),
            );
            item!(
                "Focused window",
                "Outline around the active window",
                shaders.focus_border
            );
            item!(
                "Viewport",
                "Normal view boundary while zoomed out",
                shaders.viewport_border
            );
            item!("Grid", "Grid shown while holding Mod", shaders.grid);
        }
        Page::Shortcuts => {
            item!("Mod", "Modifier for window controls", shortcuts.modifier);
            item!(
                "Open terminal",
                "Launch the configured terminal",
                shortcuts.terminal
            );
            list = list.child(heading("Window actions"));
            item!(
                "Fill viewport",
                "Resize to the viewport grid",
                shortcuts.resize_full
            );
            item!("Close", "Request a normal close", shortcuts.close);
            item!(
                "Force close",
                "Hold for five seconds",
                shortcuts.force_close
            );
            item!("Minimize", "Hide the focused window", shortcuts.minimize);
            item!("Restore", "Show the last hidden window", shortcuts.restore);
            list = list.child(heading("Viewport"));
            item!(
                "Reset view",
                "Reset camera position and zoom",
                shortcuts.reset_view
            );
            item!("Pan", "Move the viewport by one cell", shortcuts.pan);
            item!(
                "Pan to edge",
                "Move to the next boundary",
                shortcuts.pan_boundary
            );
            list = list.child(heading("Move and resize"));
            item!(
                "Carry",
                "Move the viewport and window together",
                shortcuts.carry
            );
            item!("Swap", "Exchange windows along an edge", shortcuts.swap);
            item!("Resize", "Resize by one cell", shortcuts.resize);
            item!(
                "Resize to edge",
                "Resize to the next boundary",
                shortcuts.resize_boundary
            );
            list = list.child(heading("Focus"));
            item!("Focus", "Focus in a direction", shortcuts.focus);
            item!(
                "Focus visible",
                "Skip fully obscured windows",
                shortcuts.focus_visible
            );
            list = list.child(heading("Mouse"));
            item!(
                "Carry and resize",
                "Combine both pointer operations",
                shortcuts.carry_resize
            );
            item!("Zoom", "Modifier for the scroll wheel", shortcuts.zoom);
            list = list.child(heading("Direction keys"));
            item!("Left", "Direction key", shortcuts.left);
            item!("Right", "Direction key", shortcuts.right);
            item!("Up", "Direction key", shortcuts.up);
            item!("Down", "Direction key", shortcuts.down);
        }
        _ => unreachable!("text settings page"),
    }
    list
}
