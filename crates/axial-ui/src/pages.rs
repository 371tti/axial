//! Standalone Axial pages. The executable owns config.yaml and applies edits.
use anti_webui::prelude::*;
use anti_webui_md3e::{
    ColorScheme,
    components::{
        ButtonSize, ButtonStyle, SliderStyle, button, connected_button_group, drawer_item,
        styled_slider, text_button,
    },
    icons,
};
use axial_management::{Length, Palette};
use axial_wm::AnimationConfig;
mod settings;
use std::{path::PathBuf, process::Command, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Appearance,
    Motion,
    Viewport,
    Keyboard,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub relative: bool,
    pub accent: Option<[f64; 3]>,
    pub animation: AnimationConfig,
    pub initial_size: [Length; 2],
    pub thumbnail_fps: Option<u8>,
    pub repeat_delay_ms: i32,
    pub repeat_rate: i32,
}

type Edit = Option<(Preferences, Preferences)>;
pub const FONT: &str = "UDEV Gothic NFLG";
const LOGO: &[u8] = include_bytes!("../../../images/logo.svg");
const BANNER: &[u8] = include_bytes!("../../../images/axial-banner.svg");

pub fn register_fonts() -> Result<(), NotAFont> {
    const UDEV: &[u8] =
        include_bytes!("../../../third_party/udev-gothic/UDEVGothicNFLG-Regular.ttf");
    register_font(UDEV)?;
    // MD3E labels explicitly request its primary family. Its bundled fonts are disabled.
    let md3_family = anti_webui_md3e::typography::FONT_FAMILY
        .split(',')
        .next()
        .expect("primary family");
    register_font_as(UDEV, md3_family)?;
    Ok(())
}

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

pub fn run(
    page: Page,
    path: PathBuf,
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    register_fonts()?;
    App::new()
        .app_id("axial")
        .title("Axial")
        .size(920, 680)
        .run(move || view(page, path, edit))
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn view(
    page: Page,
    path: PathBuf,
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
) -> Div {
    let edit = Rc::new(edit);
    let loaded = edit(None);
    let initial = loaded.as_ref().ok().copied();
    let base = signal(initial);
    let draft = signal(initial);
    let message = signal(loaded.err().unwrap_or_default());
    let edits = settings::Draft {
        base,
        values: draft,
        message,
    };
    let ready = memo(move || base.get().is_some());
    let c = scheme(Palette::default());
    anti_webui_md3e::set_color_scheme(c);
    let page = signal(page);
    let sections = [
        (Page::Appearance, "Appearance", icons::PALETTE),
        (Page::Motion, "Motion", icons::ANIMATION),
        (Page::Viewport, "Viewport", icons::DESKTOP_WINDOWS),
        (Page::Keyboard, "Keyboard", icons::KEYBOARD),
        (Page::Info, "Info", icons::INFO),
    ];
    let mut menu = div()
        .w(212.)
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .bg(c.surface_container)
        .p(12_f32)
        .gap(4_f32)
        .child(div().flex_none().p(16_f32).child(img(LOGO).w(124.).h(34.)));
    for (id, label, icon) in sections {
        menu = menu.child(
            drawer_item(icon, label, move || page.get() == id).on_click(move |_| page.set(id)),
        );
    }
    let open_error = shared_signal(String::new());
    let status = open_error.clone();
    let edit_file = drawer_item(icons::EDIT_DOCUMENT, "Edit config.yaml", || false)
        .pr(6_f32)
        .whitespace_nowrap()
        .on_click(move |_| {
            if !path.exists() {
                return status.set("Save a change to create the file first.".into());
            }
            open(path.clone(), status.clone());
        });
    menu = menu.child(div().flex_1()).child(edit_file).child(
        div()
            .text_size(13_f32)
            .text_color(c.error)
            .child(text(move || open_error.get())),
    );
    let apply = move |save| {
        let change = if save {
            let Some(old) = base.get() else {
                return message.set("Reload a valid configuration before saving.".into());
            };
            Some((old, edits.get()))
        } else {
            None
        };
        match edit(change) {
            Ok(prefs) => {
                base.set(Some(prefs));
                draft.set(Some(prefs));
                message.set(
                    if save {
                        "Saved to config.yaml"
                    } else {
                        "Reloaded config.yaml"
                    }
                    .into(),
                );
            }
            Err(error) => message.set(error),
        }
    };
    let content = dyn_view(move || {
        let section = page.get();
        let title = sections
            .iter()
            .find(|(id, _, _)| *id == section)
            .expect("page title")
            .1;
        let panel = div()
            .w_full()
            .max_w(660.)
            .h_full()
            .flex()
            .flex_col()
            .gap(16_f32)
            .child(
                div()
                    .flex_none()
                    .text_size(24_f32)
                    .child(if section == Page::Info {
                        concat!("Axial  ", env!("CARGO_PKG_VERSION"))
                    } else {
                        title
                    }),
            );
        if section == Page::Info {
            return panel.overflow_y_scroll().child(info(c));
        }
        let reload = apply.clone();
        let save = apply.clone();
        let footer = row()
            .flex_none()
            .gap(8_f32)
            .child(
                div()
                    .flex_1()
                    .max_h(84.)
                    .overflow_y_scroll()
                    .text_color(c.on_surface_variant)
                    .child(text(move || message.get())),
            )
            .child(text_button("Reload").on_click(move |_| reload(false)))
            .child(button("Save").on_click(move |_| save(true)));
        let body = if ready.get() {
            settings::editor(c, edits, section)
        } else {
            div().flex_1().child("Fix config.yaml, then choose Reload.")
        };
        panel.child(body).child(footer)
    });
    row()
        .size_full()
        .bg(c.surface)
        .text_color(c.on_surface)
        .font_family(FONT)
        .text_size(15_f32)
        .child(menu)
        .child(
            div()
                .flex_1()
                .min_w(0.)
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .p(24_f32)
                .child(content),
        )
}

fn open(target: PathBuf, status: SharedSignal<String>) {
    status.set(String::new());
    std::thread::spawn(
        move || match Command::new("xdg-open").arg(&target).status() {
            Ok(result) if result.success() => (),
            Ok(result) => status.set(format!("Could not open {} ({result})", target.display())),
            Err(error) => status.set(format!("xdg-open failed. {error}")),
        },
    );
}

fn info(c: ColorScheme) -> Div {
    let error = shared_signal(String::new());
    let status = error.clone();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(12_f32)
        .child(img(BANNER).w_full().aspect_ratio(3.0))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .mt(14_f32)
                .gap(4_f32)
                .text_size(18_f32)
                .child("A Wayland compositor for Linux with an")
                .child("infinite desktop you can pan and zoom."),
        )
        .child(
            row()
                .mt(16_f32)
                .gap(10_f32)
                .bg(c.secondary_container)
                .rounded(26_f32)
                .px(24_f32)
                .h(50.0)
                .child(div().w(25.0).text_size(24_f32).child("\u{f09b}"))
                .child("View on GitHub")
                .on_click(move |_| {
                    open("https://github.com/371tti/axial".into(), status.clone());
                }),
        )
        .child(
            div()
                .text_size(13_f32)
                .text_color(c.on_surface_variant)
                .child("Apache License 2.0"),
        )
        .child(text(move || error.get()))
}
