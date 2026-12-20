//! Standalone design preview. Uses real WMC resolution on an isolated sample World.
mod view;

use anti_webui::{app::headless, prelude::*};
use anti_webui_md3e::components::{ButtonSize, ButtonStyle, connected_button_group};
use axial_ui::pages::{self, Page, Preferences};
use axial_wm::command::{Rect, State, Window, complete_command};
use std::rc::Rc;

const EXAMPLES: [&str; 4] = [
    "",
    "move ",
    "call Firefox#12 | Alacritty#24",
    "call Firefox#12 | (Alacritty#24 / Code#37)",
];

fn world() -> State {
    let view = Rect::new([0, 0], [1920, 1080]).expect("sample viewport");
    let mut state = State {
        view,
        grid: [60, 60],
        ..Default::default()
    };
    for (id, name, title) in [
        (12, "Firefox", "Wayland protocols"),
        (24, "Alacritty", "~/projects/axial"),
        (37, "Code", "main.rs — axial"),
        (48, "Files", "Screenshots"),
        (51, "Firefox", "Material Design 3"),
        (65, "Zed", "wmc.yaml"),
        (84, "Alacritty", "cargo test"),
    ] {
        state.windows.push(Window {
            id,
            name: name.into(),
            app: name.into(),
            title: title.into(),
            rect: view,
            pid: Some(id as u32 * 100 + 8),
            ..Default::default()
        });
    }
    state
}

fn preview(initial: &str) -> Div {
    if matches!(initial, "info" | "settings") {
        let page = if initial == "info" {
            Page::Info
        } else {
            Page::Appearance
        };
        let mock = signal(Preferences {
            accent: None,
            relative: false,
            animation: axial_wm::AnimationConfig::default(),
            initial_size: [axial_wm::Length::Vw(50), axial_wm::Length::Vh(100)],
            thumbnail_fps: None,
            keyboard: Default::default(),
            terminal: vec!["konsole".into(), "--separate".into()],
            shortcuts: Default::default(),
            shaders: Default::default(),
        });
        return pages::view(page, None, mock.get(), move |change| {
            if let Some((_, new)) = change {
                mock.set(new);
            }
            Ok(mock.get())
        });
    }
    let state = Rc::new(world());
    let input = node_ref();
    let command = signal(initial.to_owned());
    // The split example shows the first Tab completion with the other choices still open.
    let example_cycle = |s: &str| (s == EXAMPLES[2]).then(|| ("call Firefox#12 | ".to_owned(), 0));
    let cycle = signal(example_cycle(initial));
    let show = move |s: String| {
        input.set_text(&s, (s.len(), s.len()));
        command.set(s);
        input.focus();
    };
    let preset = move |i: usize| {
        cycle.set(example_cycle(EXAMPLES[i]));
        show(EXAMPLES[i].to_owned());
    };
    let base = memo(move || cycle.get().map_or_else(|| command.get(), |(base, ..)| base));
    let selected = memo(move || cycle.with(|c| c.as_ref().map(|&(_, i)| i)));
    let candidates = {
        let state = state.clone();
        memo(move || {
            base.with(|line| {
                let mut items = complete_command(line, line.len(), &state.windows, &[]);
                items.retain(|item| line[item.range.clone()] != item.reference);
                items
            })
        })
    };
    let pick = move |index: Option<usize>, backwards: bool| {
        candidates.with(|items| {
            let n = items.len();
            if n == 0 {
                return;
            }
            let i = index.unwrap_or_else(|| {
                let next = if backwards { n - 1 } else { 1 };
                if let Some(i) = selected.get() {
                    (i + next) % n
                } else if backwards {
                    n - 1
                } else {
                    0
                }
            });
            let mut line = base.get();
            let item = &items[i];
            line.replace_range(item.range.clone(), &item.reference);
            if index.is_some() && item.id != 0 && item.range.end == base.with(String::len) {
                line.push(' ');
            }
            cycle.set((index.is_none() && n > 1).then(|| (base.get(), i)));
            show(line);
        });
    };
    request_frame(move |_| {
        input.focus();
        input.select_end();
    });
    let field = text_input()
        .node_ref(input)
        .value(command)
        .on_input(move |_| cycle.set(None))
        .on_key_down(move |event| match event.key {
            Key::Named(NamedKey::Tab) => {
                event.prevent_default();
                pick(None, event.modifiers.shift);
            }
            Key::Named(NamedKey::Escape) => quit(),
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) => {
                event.prevent_default();
                let at = command.with(|s| EXAMPLES.iter().position(|item| *item == s).unwrap_or(0));
                let step = if event.key == Key::Named(NamedKey::ArrowUp) {
                    EXAMPLES.len() - 1
                } else {
                    1
                };
                preset((at + step) % EXAMPLES.len());
            }
            _ => {}
        });
    let width = signal(760.0f32);
    let colors = axial_ui::pages::scheme(axial_management::Palette::default());
    let results = dyn_view(move || {
        candidates.with(|items| {
            view::results(
                state.clone(),
                items,
                selected,
                command,
                width.get(),
                colors,
                move |i| pick(Some(i), false),
            )
        })
    });

    anti_webui_md3e::set_color_scheme(colors);
    let presets = connected_button_group(
        ["Commands", "Search", "Split", "Nested"],
        ButtonStyle::tonal().size(ButtonSize::ExtraSmall),
        move |i| command.with(|s| s == EXAMPLES[i]),
        preset,
    );
    div()
        .size_full()
        .bg(rgb(0x212731))
        .flex()
        .flex_col()
        .items_center()
        .pt(36_f32)
        .px(20_f32)
        .child(
            div()
                .flex_1()
                .min_h(0.0)
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .overflow_y_scroll()
                .child(
                    view::panel(field, results, colors)
                        .flex_none()
                        .on_resized(move |w, _| width.set(w)),
                ),
        )
        .child(div().flex().h(74.0).items_center().child(presets))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    pages::register_fonts()?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [line, file] => {
            let (w, h) = if matches!(line.as_str(), "info" | "settings") {
                (1120, 820)
            } else {
                (860, 520)
            };
            return headless::render_png(file, w, h, 1.0, || preview(line));
        }
        [] => (),
        _ => return Err("usage: panel [COMMAND OUTPUT.png]".into()),
    }
    App::new()
        .title("WMC preview   ·   ↑ ↓ Examples   ·   Tab Complete   ·   Esc Close")
        .size(860, 520)
        .run(|| preview(EXAMPLES[0]))?;
    Ok(())
}
