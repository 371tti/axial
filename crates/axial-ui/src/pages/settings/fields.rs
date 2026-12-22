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
    macro_rules! shortcuts {
        ($($key:ident: $label:literal, $hint:literal;)*) => {$(
            list = list.child(field(draft, $label, $hint, None,
                |p| p.shortcuts.$key.clone(), |p, v| p.shortcuts.$key = v));
        )*};
    }
    macro_rules! shader {
        ($label:literal, $hint:literal, $key:ident) => {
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
            shader!(
                "Window border",
                "One outline for both focus states and the transition between them",
                window_border
            );
            shader!(
                "Viewport",
                "Your normal view and other viewports while zoomed out",
                viewport_border
            );
            shader!("Grid", "Grid shown while holding Mod", grid);
        }
        Page::Shortcuts => {
            shortcuts! {
                modifier: "Mod", "Modifier for window controls";
                terminal: "Open terminal", "Launch the configured terminal";
            }
            list = list.child(heading("Window actions"));
            shortcuts! {
                resize_full: "Fill viewport", "Resize to the viewport grid";
                close: "Close", "Request a normal close";
                force_close: "Force close", "Hold for five seconds";
                minimize: "Minimize", "Hide the focused window";
                restore: "Restore", "Show the last hidden window";
            }
            list = list.child(heading("Viewport"));
            shortcuts! {
                reset_view: "Reset view", "Reset camera position and zoom";
                zoom_in: "Zoom in", "Zoom in around the center with Mod";
                zoom_out: "Zoom out", "Zoom out around the center with Mod";
                pan: "Pan", "Move the viewport by one cell";
                pan_boundary: "Pan to edge", "Move to the next boundary";
            }
            list = list.child(heading("Move and resize"));
            shortcuts! {
                carry: "Carry", "Move the viewport and window together";
                swap: "Swap", "Approach, swap or align windows";
                resize: "Resize", "Resize by one cell";
                resize_boundary: "Resize to edge", "Resize to the next boundary";
            }
            list = list.child(heading("Focus"));
            shortcuts! {
                focus: "Focus", "Focus in a direction";
                focus_visible: "Focus visible", "Skip fully obscured windows";
            }
            list = list.child(heading("Mouse"));
            shortcuts! {
                carry_resize: "Carry and resize", "Combine both pointer operations";
                zoom: "Zoom", "Modifier for the scroll wheel";
            }
            list = list.child(heading("Direction keys"));
            shortcuts! {
                left: "Left", "Direction key";
                right: "Right", "Direction key";
                up: "Up", "Direction key";
                down: "Down", "Direction key";
            }
        }
        _ => unreachable!("text settings page"),
    }
    list
}
