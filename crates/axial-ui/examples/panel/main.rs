//! Standalone design preview. Uses real WMC resolution on an isolated sample World.

use anti_webui::{app::headless, prelude::*};
use anti_webui_md3e::components::{ButtonSize, ButtonStyle, connected_button_group};
use axial_ui::pages::{self, Page, Preferences};
use axial_wm::command::{Rect, State, Window};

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

fn settings_page(name: &str) -> Option<Page> {
    match name {
        "info" => Some(Page::Info),
        "settings" => Some(Page::Appearance),
        "motion" => Some(Page::Motion),
        "shortcuts" => Some(Page::Shortcuts),
        "applications" => Some(Page::Programs),
        "session" => Some(Page::Session),
        "viewport" => Some(Page::Viewport),
        "keyboard" => Some(Page::Keyboard),
        "seats" => Some(Page::Seats),
        "remote" => Some(Page::Remote),
        "graphics" => Some(Page::Graphics),
        "shaders" => Some(Page::Shaders),
        _ => None,
    }
}

fn preview(initial: &str) -> Div {
    if let Some(page) = settings_page(initial) {
        let devices = axial_core::input_devices(&[]).expect("input inventory");
        let shared = devices
            .iter()
            .find(|d| d.keyboard && !d.pointer)
            .map(|d| d.paths.clone())
            .unwrap_or_default();
        let mock = signal(Preferences {
            gpu: None,
            outputs: Vec::new(),
            rotations: Default::default(),
            decorations: Default::default(),
            grid: axial_wm::DEFAULT_GRID,
            ime: pages::Ime::Fcitx5,
            shell: Vec::new(),
            shell_helpers: Vec::new(),
            clipboard_helpers: Vec::new(),
            xwayland: false,
            preallocated_seats: 16,
            mcp_defaults: Default::default(),
            capture: true,
            mcp: true,
            rd_server: None,
            accent: None,
            unfocused_border_color: Some(axial_wm::DEFAULT_UNFOCUSED_BORDER_COLOR),
            window_corner_radius: axial_wm::DEFAULT_CORNER_RADIUS,
            relative: false,
            animation: axial_wm::AnimationConfig::default(),
            initial_size: [axial_wm::Length::Vw(50), axial_wm::Length::Vh(100)],
            initial_position: Default::default(),
            thumbnail_fps: None,
            physical_seats: vec![
                axial_core::PhysicalSeat {
                    devices: shared.clone(),
                    ..Default::default()
                },
                axial_core::PhysicalSeat {
                    name: "Guest".into(),
                    devices: shared
                        .into_iter()
                        .chain(
                            devices
                                .iter()
                                .filter(|d| d.pointer)
                                .take(1)
                                .flat_map(|d| d.paths.clone()),
                        )
                        .collect(),
                },
            ],
            keyboard: Default::default(),
            terminal: vec!["konsole".into(), "--separate".into()],
            single_seat_apps: vec![],
            shortcuts: Default::default(),
            shaders: Default::default(),
        });
        return pages::view(signal(page), None, mock.get(), move |change| {
            if let Some((_, new)) = change {
                mock.set(new);
            }
            Ok(mock.get())
        });
    }

    let example = signal(initial.to_owned());
    let preset = move |i: usize| example.set(EXAMPLES[i].into());
    let command = example;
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
                .child(dyn_view(move || axial_ui::preview(&example.get(), world()))),
        )
        .child(div().flex().h(74.0).items_center().child(presets))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    pages::register_fonts()?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [line, file] | [line, file, _, _] => {
            let (w, h) = if settings_page(line).is_some() {
                (1120, 820)
            } else {
                (860, 520)
            };
            let (w, h) = match &args[2..] {
                [width, height] => (width.parse()?, height.parse()?),
                _ => (w, h),
            };
            return headless::render_png(file, w, h, 1.0, || preview(line));
        }
        [] => (),
        _ => return Err("usage: panel [COMMAND OUTPUT.png [WIDTH HEIGHT]]".into()),
    }
    App::new()
        .app_id("axial-wmc")
        .title("WMC preview   ·   Tab Complete   ·   Esc Close")
        .size(860, 520)
        .run(|| preview(EXAMPLES[0]))?;
    Ok(())
}
