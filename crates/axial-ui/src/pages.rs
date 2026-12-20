//! Standalone Axial pages. The executable owns config.yaml and applies edits.
use anti_webui::prelude::*;
use anti_webui_md3e::{
    ColorScheme,
    components::{ButtonStyle, SliderStyle, sized_icon, styled_button, styled_slider, text_button},
    icons,
};
use axial_management::{Length, Palette};
use axial_wm::AnimationConfig;
mod instance;
mod live;
mod settings;
use std::{path::PathBuf, process::Command, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Appearance,
    Motion,
    Viewport,
    Keyboard,
    Shortcuts,
    Programs,
    Shaders,
    Info,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    pub relative: bool,
    pub accent: Option<[f64; 3]>,
    pub unfocused_border_color: Option<[f64; 3]>,
    pub window_corner_radius: u8,
    pub animation: AnimationConfig,
    pub initial_size: [Length; 2],
    pub thumbnail_fps: Option<u8>,
    pub keyboard: axial_core::KeyboardConfig,
    pub shortcuts: axial_wm::Shortcuts,
    pub terminal: Vec<String>,
    pub shaders: axial_wm::ShaderConfig,
}

type Edit = Option<(Preferences, Preferences)>;
pub const FONT: &str = "UDEV Gothic NFLG";
const LOGO: &[u8] = include_bytes!("../../../images/logo.svg");
const BANNER: &[u8] = include_bytes!("../../../images/axial-banner.svg");
const PROJECT: &str = "https://github.com/371tti/axial";

fn guide(section: Page) -> String {
    let (jp, en) = match section {
        Page::Appearance => ("shell-の配色に合わせる", "follow-the-shell-colors"),
        Page::Motion => ("アニメーション", "animation"),
        Page::Viewport => ("ウィンドウの起動サイズ", "initial-window-size"),
        Page::Keyboard => ("キーボードと日本語入力", "keyboard-and-japanese-input"),
        Page::Shortcuts | Page::Programs => ("ショートカット", "shortcuts"),
        Page::Shaders => ("枠とグリッドのシェーダー", "border-and-grid-shaders"),
        Page::Info => unreachable!("Info links to the project"),
    };
    let japanese = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|s| !s.is_empty()))
        .is_some_and(|s| s.starts_with("ja"));
    let (lang, anchor) = if japanese { ("jp", jp) } else { ("en", en) };
    format!("{PROJECT}/blob/master/docs/{lang}/guide/settings.md#{anchor}")
}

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
    defaults: Preferences,
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(instance) = instance::open(page, &path)? else {
        return Ok(());
    };
    register_fonts()?;
    let (app_id, title) = if page == Page::Info {
        ("axial", "Axial")
    } else {
        ("axial-settings", "Axial Settings")
    };
    App::new()
        .app_id(app_id)
        .title(title)
        .size(1120, 820)
        .run(move || {
            let page = signal(page);
            instance.listen(page);
            view(page, Some(path), defaults, edit)
        })
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn view(
    page: Signal<Page>,
    path: Option<PathBuf>,
    defaults: Preferences,
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
) -> Div {
    let edits = live::Draft::new(defaults, edit, path.as_deref());
    let c = scheme(Palette::default());
    anti_webui_md3e::set_color_scheme(c);
    anti_webui_md3e::set_density(anti_webui_md3e::Density::Compact);
    let sections = [
        (
            Page::Appearance,
            "Appearance",
            "Theme, accent and borders",
            icons::PALETTE,
        ),
        (
            Page::Motion,
            "Motion",
            "Easing and duration",
            icons::ANIMATION,
        ),
        (
            Page::Viewport,
            "Viewport",
            "Grid, zoom and window size",
            icons::DESKTOP_WINDOWS,
        ),
        (
            Page::Keyboard,
            "Keyboard",
            "Layout and key repeat",
            icons::KEYBOARD,
        ),
        (
            Page::Shortcuts,
            "Shortcuts",
            "Window and viewport controls",
            icons::KEYBOARD_ALT,
        ),
        (
            Page::Programs,
            "Applications",
            "Terminal and launch commands",
            icons::APPS,
        ),
        (Page::Shaders, "Shaders", "Borders and grid", icons::CODE),
        (Page::Info, "Info", "Version and project", icons::INFO),
    ];
    let mut menu = div()
        .w(290.)
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .bg(c.surface)
        .p(14_f32)
        .gap(3_f32)
        .child(div().flex_none().p(16_f32).child(img(LOGO).w(124.).h(34.)));
    for (id, label, hint, icon) in sections {
        let tone = match id {
            Page::Appearance | Page::Motion | Page::Viewport => rgb(0xd4bdf7),
            Page::Shaders | Page::Info => rgb(0xf5c2b0),
            _ => rgb(0xb5ceff),
        };
        let item = row()
            .flex_none()
            .h(64.)
            .px(14_f32)
            .gap(12_f32)
            .focusable()
            .cursor(CursorIcon::Pointer)
            .transition(Transition::ms(160).ease_out())
            .dyn_style(move |s| {
                if page.get() == id {
                    s.bg(c.surface.mix(tone, 0.26)).rounded(17_f32)
                } else {
                    s.bg(c.surface_container).rounded(8_f32)
                }
            })
            .hover(move |s| s.bg(c.surface_container_high))
            .child(
                row()
                    .size(36.)
                    .flex_none()
                    .justify_center()
                    .rounded(18_f32)
                    .bg(tone)
                    .child(
                        sized_icon(icon, 22.)
                            .text_color(c.surface)
                            .transition_of([Prop::FontAxes], Transition::ms(200).ease_out())
                            .dyn_style(move |s| {
                                s.font_axis(b"FILL", if page.get() == id { 1. } else { 0. })
                            }),
                    ),
            )
            .child(
                div().flex().flex_col().gap(4_f32).child(label).child(
                    div()
                        .text_size(12_f32)
                        .text_color(c.on_surface_variant)
                        .child(hint),
                ),
            )
            .on_click(move |_| page.set(id));
        if matches!(id, Page::Keyboard | Page::Shaders) {
            menu = menu.child(div().flex_none().h(10.));
        }
        menu = menu.child(item);
    }
    let open_error = shared_signal(String::new());
    if let Some(path) = path {
        let status = open_error.clone();
        let edit_file = row()
            .focusable()
            .cursor(CursorIcon::Pointer)
            .gap(12_f32)
            .flex_none()
            .h(56.)
            .px(14_f32)
            .rounded(16_f32)
            .hover(move |s| s.bg(c.surface_container_high))
            .child(sized_icon(icons::EDIT_DOCUMENT, 22.))
            .child("Edit config.yaml")
            .on_click(move |_| {
                if !path.exists() {
                    return status.set("Change a setting to create the file first.".into());
                }
                open(path.clone(), status.clone());
            });
        menu = menu.child(div().flex_1()).child(edit_file);
    }
    let error = open_error.clone();
    menu = menu.child(
        div()
            .text_size(13_f32)
            .text_color(c.error)
            .child(text(move || error.get())),
    );
    let ready = memo(move || edits.values.get().is_some());
    let panel = move |(section, ready): (Page, bool)| {
        let title = sections
            .iter()
            .find(|(id, ..)| *id == section)
            .expect("page title")
            .1;
        let panel = div()
            .absolute()
            .top(0.)
            .left(0.)
            .size_full()
            .flex()
            .flex_col()
            .gap(20_f32);
        if section == Page::Info {
            return panel
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(24_f32)
                        .child(concat!("Axial  ", env!("CARGO_PKG_VERSION"))),
                )
                .child(info(c));
        }
        let status = div()
            .flex_1()
            .max_h(84.)
            .overflow_y_scroll()
            .text_size(13_f32)
            .text_color(c.on_surface_variant)
            .child(text(move || edits.message.get()));
        let error = open_error.clone();
        let header = row()
            .flex_none()
            .gap(20_f32)
            .child(div().text_size(24_f32).child(title))
            .child(status)
            .child(dyn_view(move || {
                if edits.failed.get() {
                    div().child(text_button("Discard edits").on_click(move |_| edits.reload(true)))
                } else {
                    div().hidden()
                }
            }))
            .child(
                styled_button(
                    if section == Page::Shaders {
                        "Shader guide"
                    } else {
                        "Guide"
                    },
                    ButtonStyle::text().trailing_icon(icons::OPEN_IN_NEW),
                )
                .on_click(move |_| open(guide(section).into(), error.clone())),
            );
        let body = if ready {
            settings::editor(c, edits, section)
        } else {
            div()
                .flex_1()
                .child("Fix config.yaml to continue. Changes reload automatically.")
        };
        panel.child(header).child(body)
    };
    let content = for_each(move || vec![(page.get(), ready.get())], |key| *key, panel)
        .enter(|s| s.opacity(0_f32).scale(0.95_f32))
        .exit(|s| s.opacity(0_f32).scale(0.95_f32))
        .transition(Transition::ms(200).cubic_bezier(0.85, 0.2, 0., 0.9));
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
                .p(28_f32)
                .child(div().relative().size_full().max_w(920.).child(content)),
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
                    open(PROJECT.into(), status.clone());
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
