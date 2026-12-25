use super::{Panel, row};
use anti_webui::prelude::*;
use anti_webui_md3e::{
    color_scheme,
    components::{sized_icon, text_button},
    icons,
};
use axial_management::{InputOwner, WindowInfo};

impl Panel {
    pub(super) fn details(self, info: &WindowInfo, width: f32, available: f32) -> Div {
        let c = color_scheme();
        let w = &info.window;
        let label = |s: &'static str| text(s).text_size(13_f32).text_color(c.on_surface_variant);
        let value = |s: String| {
            div()
                .flex_1()
                .min_w(0.)
                .overflow_x_scroll()
                .whitespace_nowrap()
                .child(if s.is_empty() { "—".into() } else { s })
        };
        let field = |name, s| {
            row()
                .gap(12_f32)
                .child(label(name).w((width * 0.31).min(142.)))
                .child(value(s))
        };
        let card = || {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(10_f32)
                .rounded(18_f32)
                .p(16_f32)
                .bg(c.surface_container_high)
        };
        let status = if w.minimized {
            "Minimized"
        } else if w.fill.is_some_and(|f| f.fullscreen) {
            "Full screen"
        } else if w.fill.is_some_and(|f| f.maximized) {
            "Maximized"
        } else if w.parent.is_some() {
            "Dialog"
        } else {
            "Window"
        };
        let header = row()
            .gap(12_f32)
            .child(
                row()
                    .size(44.)
                    .justify_center()
                    .rounded(22_f32)
                    .bg(c.secondary_container)
                    .text_color(c.on_secondary_container)
                    .child(sized_icon(icons::WEB_ASSET, 22.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(0.)
                    .flex()
                    .flex_col()
                    .gap(3_f32)
                    .overflow_clip()
                    .whitespace_nowrap()
                    .child(text(format!("{}  #{}", w.name, w.id)).text_size(18_f32))
                    .child(
                        text(if w.title.is_empty() {
                            w.app.clone()
                        } else {
                            w.title.clone()
                        })
                        .text_color(c.on_surface_variant),
                    ),
            )
            .child(text(status).text_size(13_f32).text_color(c.primary));
        let [x, y] = w.rect.origin();
        let [a, b] = w.rect.size();
        let placement = card()
            .child(header)
            .child(div().h(1.).my(2_f32).bg(c.outline_variant))
            .child(field(
                "Protocol",
                if info.xwayland { "Xwayland" } else { "Wayland" }.into(),
            ))
            .child(field("Viewports", info.viewports.join(", ")))
            .child(field(
                "World position",
                format!("X {x}    Y {y}    ·    {a} × {b} px"),
            ));
        let owner = match &info.input_owner {
            None => field("Input owner", "No exclusive seat".into()),
            Some(InputOwner::Text(seat)) => field("Text input owner", seat.clone()),
            Some(InputOwner::Keyboard(seat)) => field("Keyboard owner", seat.clone()),
            Some(InputOwner::Pointer(seat)) => field("Pointer owner", seat.clone()),
            Some(InputOwner::Both(seat)) => field("Input owner", seat.clone()),
        };
        let input = card()
            .child(field("Focused by", info.focused_by.join(", ")))
            .child(owner)
            .child(field(
                "Seat policy",
                if info.xwayland {
                    "Shared X11 seat"
                } else if info.single_seat {
                    "Single-seat override"
                } else {
                    "Automatic"
                }
                .into(),
            ));
        let mut client = card().child(field("App ID", w.app.clone())).child(field(
            "PID",
            w.pid.map(|id| id.to_string()).unwrap_or_default(),
        ));
        if let Some(path) = &info.executable {
            let path = path.clone();
            let copied = signal(false);
            client = client.child(field("Executable", path.clone()).child(dyn_view(move || {
                let path = path.clone();
                text_button(if copied.get() { "Copied" } else { "Copy path" }).on_click(move |_| {
                    set_clipboard(ClipboardKind::Clipboard, &path);
                    copied.set(true);
                    self.input.focus();
                })
            })));
        } else {
            client = client.child(field("Executable", w.process.clone()));
        }
        client = client.child(field(
            if info.xwayland {
                "Xwayland server"
            } else {
                "Wayland client"
            },
            format!(
                "Windows {}    ·    Surfaces {}",
                info.client_windows, info.client_surfaces
            ),
        ));
        if let Some([a, b]) = info.buffer_size {
            client = client.child(field("Root buffer", format!("{a} × {b} px")));
        }
        div()
            .flex()
            .flex_col()
            .max_h(available)
            .overflow_y_scroll()
            .gap(6_f32)
            .px(10_f32)
            .pb(10_f32)
            .text_size(14_f32)
            .child(placement)
            .child(input)
            .child(client)
    }
}
