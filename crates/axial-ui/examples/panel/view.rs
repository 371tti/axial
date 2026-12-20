use anti_webui::prelude::*;
use anti_webui_md3e::{ColorScheme, components::sized_icon, icons};
use axial_wm::command::{Candidate, Plan, Rect, State, resolve};
use std::rc::Rc;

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
        .font_family(axial_ui::pages::FONT)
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
                        .placeholder("Type a command"),
                )
                .child(esc),
        )
        .child(results)
}

pub fn results(
    state: Rc<State>,
    items: &[Candidate],
    selected: Memo<Option<usize>>,
    command: Signal<String>,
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
        list = list.max_h(304.0).overflow_y_scroll();
        let rows: Vec<_> = items.iter().map(|_| node_ref()).collect();
        for (i, item) in items.iter().enumerate() {
            let choose = pick.clone();
            list = list.child(
                candidate(&state, item, move || selected.get().unwrap_or(0) == i, c)
                    .node_ref(rows[i])
                    .on_click(move |_| choose(i)),
            );
        }
        effect(move || {
            if let Some(index) = selected.get() {
                rows[index].scroll_into_view();
            }
        });
        body = body.child(list);
    }
    let empty = items.is_empty();
    let w = if split && !empty {
        330.
    } else {
        (width - 22.).clamp(50., 480.)
    };
    if empty {
        body = body.justify_center();
    }
    body = body.child(dyn_view(move || match resolve(&command.get(), &state) {
        Ok(plan) if !plan.tiles.is_empty() => row()
            .flex_none()
            .justify_center()
            .child(diagram(&state, &plan, w, c)),
        Ok(_) if empty => row()
            .p(12_f32)
            .text_color(c.on_surface_variant)
            .child("Preview only · Commands are not executed"),
        Err(message) if empty => row()
            .p(12_f32)
            .gap(10_f32)
            .text_color(c.error)
            .child(sized_icon(icons::ERROR, 20.0))
            .child(text(message)),
        _ => div().hidden(),
    }));
    div()
        .flex()
        .flex_col()
        .child(div().h(1.0).mx(20.0).bg(c.outline_variant))
        .child(body)
}

fn candidate(
    state: &State,
    item: &Candidate,
    active: impl Fn() -> bool + Copy + 'static,
    c: ColorScheme,
) -> Div {
    let window = state.window(item.id);
    let icon = if window.is_some() {
        icons::WEB_ASSET
    } else {
        icons::KEYBOARD_TAB
    };
    let mut r = row()
        .h(49.0)
        .flex_none()
        .px(14_f32)
        .gap(12_f32)
        .rounded(16_f32)
        .dyn_style(move |s| {
            if active() {
                s.bg(c.secondary_container)
            } else {
                s
            }
        })
        .hover(move |s| s.bg(c.surface_container_high))
        .child(sized_icon(icon, 20.0).dyn_style(move |s| {
            s.text_color(if active() {
                c.primary
            } else {
                c.on_surface_variant
            })
        }));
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
                    .dyn_style(move |s| {
                        s.text_color(if active() {
                            c.primary
                        } else {
                            c.on_surface_variant
                        })
                    }),
            );
    } else if let Some(help) = axial_ui::command_help(&item.label) {
        r = r
            .child(
                div()
                    .w(118.)
                    .child(text(item.label.clone()).text_size(16_f32)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(0.)
                    .text_size(14_f32)
                    .text_color(c.on_surface_variant)
                    .child(help),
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
