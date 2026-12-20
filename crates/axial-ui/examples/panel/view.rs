use anti_webui::prelude::*;
use anti_webui_md3e::{ColorScheme, components::sized_icon, icons};
use axial_wm::command::{Candidate, Palette, Plan, Rect, State};

pub fn scheme(palette: Palette) -> ColorScheme {
    let color = |[r, g, b]: [f64; 3]| Color::new(r as f32, g as f32, b as f32, 1.0);
    let bg = color(palette.background);
    let fg = color(palette.text);
    let accent = color(palette.accent);
    ColorScheme {
        primary: accent,
        surface: bg,
        surface_container: bg.mix(fg, 0.055),
        surface_container_high: bg.mix(fg, 0.10),
        on_surface: fg,
        on_surface_variant: bg.mix(fg, 0.66),
        outline_variant: bg.mix(fg, 0.16),
        secondary_container: bg.mix(color(palette.selection), 0.54),
        ..ColorScheme::from_seed(accent, bg.g < fg.g)
    }
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn panel(field: TextInput, results: impl IntoView, c: ColorScheme) -> Div {
    let prompt = row()
        .justify_center()
        .size(38.0)
        .rounded(19_f32)
        .bg(c.primary.with_alpha(0.13))
        .text_color(c.primary)
        .child(sized_icon(icons::TERMINAL, 22.0));
    let esc = row()
        .h(24.0)
        .px(8_f32)
        .rounded(7_f32)
        .border(1_f32)
        .border_color(c.outline_variant)
        .text_size(13_f32)
        .text_color(c.on_surface_variant)
        .child("Esc")
        .on_click(|_| quit());
    div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(760.0)
        .rounded(26_f32)
        .font_family("UDEV Gothic NFLG")
        .text_color(c.on_surface)
        .bg(c.surface_container)
        .border(1_f32)
        .border_color(c.outline_variant)
        .shadow_lg()
        .child(
            row()
                .h(68.0)
                .pl(15_f32)
                .pr(22_f32)
                .gap(14_f32)
                .child(prompt)
                .child(
                    field
                        .flex_1()
                        .min_w(0.0)
                        .text_size(19_f32)
                        .caret_color(c.primary)
                        .placeholder("Window command"),
                )
                .child(esc),
        )
        .child(results)
}

pub fn results(
    state: &State,
    items: &[Candidate],
    selected: usize,
    result: Result<Plan, String>,
    width: f32,
    c: ColorScheme,
    pick: impl Fn(usize) + Clone + 'static,
) -> Div {
    let split = width >= 620.0;
    let mut body = div().flex().p(10_f32).gap(8_f32);
    body = if split {
        body.flex_row()
    } else {
        body.flex_col()
    };
    if !items.is_empty() {
        let mut list = div().flex().flex_col().gap(2_f32);
        if split {
            list = list.flex_1().min_w(0.0);
        }
        for (i, item) in items
            .iter()
            .enumerate()
            .skip(selected.saturating_sub(5))
            .take(6)
        {
            let choose = pick.clone();
            list =
                list.child(candidate(state, item, i == selected, c).on_click(move |_| choose(i)));
        }
        body = body.child(list);
    }
    match result {
        Ok(plan) => {
            if items.is_empty() {
                body = body.justify_center();
            }
            let w = if split && !items.is_empty() {
                330.0
            } else {
                (width - 22.0).min(480.0)
            };
            let preview = diagram(state, &plan, w.max(50.0), c);
            body = body.child(row().flex_none().justify_center().child(preview));
        }
        Err(message) if items.is_empty() => {
            body = body.child(
                row()
                    .p(12_f32)
                    .gap(10_f32)
                    .text_color(c.error)
                    .child(sized_icon(icons::ERROR, 20.0))
                    .child(text(message)),
            );
        }
        _ => {}
    }
    div()
        .flex()
        .flex_col()
        .child(div().h(1.0).mx(20.0).bg(c.outline_variant))
        .child(body)
}

fn candidate(state: &State, item: &Candidate, active: bool, c: ColorScheme) -> Div {
    let window = state.window(item.id);
    let icon = if window.is_some() {
        icons::WEB_ASSET
    } else {
        icons::KEYBOARD_TAB
    };
    let mut r = row()
        .h(49.0)
        .px(14_f32)
        .gap(12_f32)
        .rounded(16_f32)
        .hover(move |s| s.bg(c.surface_container_high))
        .child(sized_icon(icon, 20.0).text_color(if active {
            c.primary
        } else {
            c.on_surface_variant
        }));
    if active {
        r = r.bg(c.secondary_container);
    }
    if let Some(win) = window {
        let detail = match item.label.split_once(" → ") {
            Some((matched, _)) if !matched.starts_with('#') => {
                format!("{matched}  ·  {}", win.title)
            }
            _ => win.title.clone(),
        };
        r = r
            .child(
                div()
                    .max_w(152.0)
                    .overflow_clip()
                    .whitespace_nowrap()
                    .child(text(win.name.clone()).text_size(16_f32)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(0.0)
                    .overflow_clip()
                    .whitespace_nowrap()
                    .child(
                        text(detail)
                            .text_size(14_f32)
                            .text_color(c.on_surface_variant),
                    ),
            )
            .child(
                text(format!("#{}", win.id))
                    .text_size(14_f32)
                    .text_color(if active {
                        c.primary
                    } else {
                        c.on_surface_variant
                    }),
            );
    } else {
        r = r.child(text(item.label.clone()).text_size(16_f32));
    }
    r
}

fn diagram(state: &State, plan: &Plan, width: f32, c: ColorScheme) -> Div {
    let view = plan.destination().unwrap_or(plan.view);
    let mut lo = view.origin();
    let mut hi = view.end();
    for tile in &plan.tiles {
        for i in 0..2 {
            lo[i] = lo[i].min(tile.rect.origin()[i]);
            hi[i] = hi[i].max(tile.rect.end()[i]);
        }
    }
    let [w, h] = [0, 1].map(|i| hi[i].abs_diff(lo[i]) as f32);
    let scale = ((width - 28.0) / w).min(232.0 / h);
    let position = |r: Rect| {
        let x = r.origin()[0].abs_diff(lo[0]) as f32 * scale;
        let y = hi[1].abs_diff(r.end()[1]) as f32 * scale;
        let [a, b] = r.size().map(|d| d as f32 * scale);
        div().absolute().left(x).top(y).w(a).h(b)
    };
    let mut map = div().relative().w(w * scale).h(h * scale);
    for tile in &plan.tiles {
        let Some(window) = tile.id.and_then(|id| state.window(id)) else {
            continue;
        };
        let [nx, ny] = [0, 1].map(|i| tile.rect.size()[i] / state.grid[i]);
        map = map.child(
            position(tile.rect).p(3_f32).child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .rounded(9_f32)
                    .bg(c.secondary_container)
                    .overflow_clip()
                    .gap(4_f32)
                    .child(
                        text(format!("{} #{}", window.name, window.id))
                            .whitespace_nowrap()
                            .text_size(14_f32),
                    )
                    .child(
                        text(format!("{nx} × {ny}"))
                            .text_size(12_f32)
                            .text_color(c.primary),
                    ),
            ),
        );
    }
    map = map.child(
        position(view)
            .border(1_f32)
            .border_color(c.primary)
            .rounded(12_f32),
    );
    div()
        .flex()
        .flex_col()
        .items_center()
        .p(14_f32)
        .rounded(18_f32)
        .bg(c.surface)
        .child(map)
}
