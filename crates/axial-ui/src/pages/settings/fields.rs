use super::*;

fn field(
    draft: Draft,
    label: &'static str,
    hint: &'static str,
    placeholder: Option<&'static str>,
    read: impl Fn(&Preferences) -> String + Copy + 'static,
    set: impl Fn(&mut Preferences, String) + Copy + 'static,
) -> Div {
    let input = entry(draft, placeholder, read, move |text| {
        draft.change(|p| set(p, text.into()));
        Ok(())
    });
    row()
        .flex_none()
        .flex_wrap()
        .gap(12_f32)
        .dyn_style(|s| s.bg(color_scheme().surface_container))
        .rounded(12_f32)
        .px(18_f32)
        .py(14_f32)
        .child(description(label, hint))
        .child(reset(
            draft,
            move |p, d| read(p) != read(d),
            move |p, d| set(p, read(d)),
        ))
        .child(input.w(224.))
}

pub(super) fn section(draft: Draft, page: Page) -> Div {
    let mut list = div().flex().flex_col().gap(3_f32);
    macro_rules! item {
        ($label:literal, $hint:literal, shortcuts.$key:ident) => {
            list = list.child(field(
                draft,
                $label,
                $hint,
                None,
                |p| p.shortcuts.$key.clone(),
                |p, v| p.shortcuts.$key = v,
            ));
        };
        ($label:literal, $hint:literal, shaders.$key:ident) => {
            list = list.child(field(
                draft,
                $label,
                $hint,
                Some("Built-in"),
                |p| {
                    p.shaders
                        .$key
                        .as_ref()
                        .map_or_else(String::new, |path| path.display().to_string())
                },
                |p, v| p.shaders.$key = (!v.is_empty()).then(|| v.into()),
            ));
        };
    }
    let heading = |title| div().mt(18_f32).mb(9_f32).child(caption(title));
    match page {
        Page::Shaders => {
            list = list.child(
                div().text_size(14_f32).dyn_style(|s| s.text_color(color_scheme().on_surface_variant)).px(8_f32).mb(12_f32)
                    .child("Choose a trusted .slang file relative to config.yaml or use an absolute path. Leave a field empty for the built-in effect. Custom shaders require slangc."),
            );
            item!(
                "Window border",
                "One outline for both focus states and the transition between them",
                shaders.window_border
            );
            item!(
                "Viewport",
                "Your normal view and other viewports while zoomed out",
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
            item!(
                "Zoom in",
                "Zoom in around the center with Mod",
                shortcuts.zoom_in
            );
            item!(
                "Zoom out",
                "Zoom out around the center with Mod",
                shortcuts.zoom_out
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
            item!("Swap", "Approach, swap or align windows", shortcuts.swap);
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
