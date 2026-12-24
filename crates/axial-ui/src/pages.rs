//! Standalone Axial pages. The executable owns config.yaml and applies edits.
use crate::theme::{foreground, paint};
use anti_webui::prelude::*;
use anti_webui_md3e::{
    ColorScheme, color_scheme,
    components::{ButtonStyle, SliderStyle, sized_icon, styled_button, styled_slider, text_button},
    icons,
};
pub use axial_management::McpDefaults;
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
    Seats,
    Shortcuts,
    Programs,
    Session,
    Remote,
    Graphics,
    Shaders,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ime {
    Fcitx5,
    Ibus,
    Inherit,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Preferences {
    pub gpu: Option<PathBuf>,
    #[serde(skip)] // Preserve block lists for physical outputs.
    pub outputs: Vec<axial_core::OutputConfig>,
    pub rotations: std::collections::BTreeMap<String, u16>,
    pub decorations: axial_core::Decorations,
    pub grid: [u32; 2],
    pub ime: Ime,
    pub shell: Vec<String>,
    pub shell_helpers: Vec<PathBuf>,
    pub clipboard_helpers: Vec<PathBuf>,
    pub xwayland: bool,
    pub preallocated_seats: usize,
    pub capture: bool,
    pub mcp: bool,
    pub mcp_defaults: McpDefaults,
    pub rd_server: Option<std::net::IpAddr>,
    #[serde(skip)] // The YAML key is theme, with named choices.
    pub relative: bool,
    pub accent: Option<[f64; 3]>,
    pub unfocused_border_color: Option<[f64; 3]>,
    pub window_corner_radius: u8,
    pub animation: AnimationConfig,
    #[serde(skip)] // Lengths use their display units.
    pub initial_size: [Length; 2],
    pub initial_position: axial_wm::InitialPosition,
    pub thumbnail_fps: Option<u8>,
    pub physical_seats: Vec<axial_core::PhysicalSeat>,
    pub keyboard: axial_core::KeyboardConfig,
    pub shortcuts: axial_wm::Shortcuts,
    pub terminal: Vec<String>,
    pub single_seat_apps: Vec<PathBuf>,
    pub shaders: axial_wm::ShaderConfig,
}

type Edit = Option<(Preferences, Preferences)>;
pub const FONT: &str = "UDEV Gothic NFLG";
const LOGO: &str = include_str!("../../../images/logo.svg");
const BANNER: &[u8] = include_bytes!("../../../images/axial-banner.svg");
const PROJECT: &str = "https://github.com/371tti/axial";

fn guide(section: Page) -> String {
    let (jp, en) = match section {
        Page::Appearance => ("shell-の配色に合わせる", "follow-the-shell-colors"),
        Page::Motion => ("アニメーション", "animation"),
        Page::Viewport => ("ウィンドウの起動サイズ", "initial-window-size"),
        Page::Seats => ("物理入力の-seat", "physical-input-seats"),
        Page::Keyboard => ("キーボードと日本語入力", "keyboard-and-japanese-input"),
        Page::Shortcuts => ("ショートカット", "shortcuts"),
        Page::Programs => ("アプリと起動キー", "applications-and-launch-keys"),
        Page::Session => ("セッションとシェル", "session-and-shell"),
        Page::Remote => ("リモートアクセス", "remote-access"),
        Page::Graphics => ("複数の物理出力", "multiple-physical-outputs"),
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
    let palette = edits.palette;
    // Keep the editor wide enough for a label and its controls, even when tiled.
    let narrow = signal(false);
    let rail = signal(false);
    let short = signal(false);
    crate::theme::follow(move || palette.get().unwrap_or_default());
    let light = memo(|| color_scheme().surface.g > color_scheme().on_surface.g);
    let logo = img(move || {
        if light.get() {
            LOGO.replace("currentColor", "#1f2328").into_bytes()
        } else {
            LOGO.as_bytes().to_vec()
        }
    });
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
            "Layout, repeat and IME",
            icons::KEYBOARD,
        ),
        (
            Page::Seats,
            "Input seats",
            "Keyboards and pointers",
            icons::MOUSE,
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
        (
            Page::Session,
            "Session",
            "Shell, helpers and X11",
            icons::SETTINGS,
        ),
        (
            Page::Remote,
            "Remote access",
            "Remote desktop and MCP",
            icons::SCREEN_SHARE,
        ),
        (
            Page::Graphics,
            "Graphics",
            "Display layout and GPU",
            icons::MEMORY,
        ),
        (Page::Shaders, "Shaders", "Borders and grid", icons::CODE),
        (Page::Info, "Info", "Version and project", icons::INFO),
    ];
    let mut menu = div()
        .dyn_style(move |s| {
            if rail.get() {
                s.w(126.).px(8_f32)
            } else if narrow.get() {
                s.w(208.).px(10_f32)
            } else {
                s.w(290.).px(14_f32)
            }
        })
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .py(12_f32)
        .gap(3_f32)
        .child(
            row().flex_none().h(60.).px(12_f32).child(
                logo.h(34.)
                    .dyn_style(move |s| s.w(if rail.get() { 86. } else { 124. })),
            ),
        );
    let nav_row = move || {
        row().flex_none().dyn_style(move |s| {
            if rail.get() {
                s.flex_col()
                    .justify_center()
                    .h(62.)
                    .gap(1_f32)
                    .text_size(12_f32)
            } else if narrow.get() {
                s.h(48.).px(10_f32).gap(8_f32)
            } else {
                s.h(if short.get() { 49. } else { 55. })
                    .px(14_f32)
                    .gap(12_f32)
            }
        })
    };
    for (id, label, hint, icon) in sections {
        let item = nav_row()
            .focusable()
            .cursor(CursorIcon::Pointer)
            .transition(Transition::ms(160).ease_out())
            .sheet(move || {
                let c = color_scheme();
                let selected = page.get() == id;
                let bg = if selected {
                    c.secondary_container
                } else {
                    c.surface_container
                };
                Rc::new(
                    Sheet::new(|s| s.bg(bg).rounded(if selected { 17_f32 } else { 8_f32 }))
                        .hover(|s| s.bg(bg.mix(c.on_surface, 0.06))),
                )
            })
            .child(
                row()
                    .size(36.)
                    .flex_none()
                    .justify_center()
                    .rounded(18_f32)
                    .dyn_style(move |s| {
                        let c = color_scheme();
                        if page.get() == id {
                            s.bg(c.primary).text_color(c.on_primary)
                        } else {
                            s.bg(c.surface_container_high)
                                .text_color(c.on_surface_variant)
                        }
                    })
                    .child(
                        sized_icon(icon, 22.)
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
                        .dyn_style(move |s| {
                            if narrow.get() {
                                s.hidden()
                            } else {
                                s.text_color(color_scheme().on_surface_variant)
                            }
                        })
                        .child(hint),
                ),
            )
            .on_click(move |_| page.set(id));
        if matches!(id, Page::Keyboard | Page::Session) {
            menu = menu.child(div().flex_none().h(6.));
        }
        menu = menu.child(item);
    }
    let open_error = shared_signal(String::new());
    if let Some(path) = path {
        let status = open_error.clone();
        let edit_file = nav_row()
            .focusable()
            .cursor(CursorIcon::Pointer)
            .rounded(16_f32)
            .sheet(|| {
                Rc::new(Sheet::default().hover(|s| s.bg(color_scheme().surface_container_high)))
            })
            .child(
                row()
                    .size(36.)
                    .justify_center()
                    .child(sized_icon(icons::EDIT_DOCUMENT, 22.)),
            )
            .child(text(move || {
                if rail.get() {
                    "Edit YAML"
                } else {
                    "Edit config.yaml"
                }
            }))
            .on_click(move |_| {
                if !path.exists() {
                    return status.set("Change a setting to create the file first.".into());
                }
                open(path.clone(), status.clone());
            });
        menu = menu.child(div().flex_1()).child(edit_file);
    }
    let error = open_error.clone();
    menu = menu.child(dyn_view(move || {
        let message = error.get();
        if message.is_empty() {
            return div().hidden();
        }
        div()
            .flex_none()
            .text_size(13_f32)
            .dyn_style(|s| s.text_color(color_scheme().error))
            .child(message)
    }));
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
                .child(info());
        }
        let status = div()
            .flex_1()
            .min_w(0.)
            .max_h(84.)
            .overflow_y_scroll()
            .text_size(13_f32)
            .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
            .child(text(move || {
                let message = edits.message.get();
                if message.is_empty() && palette.get().is_none() {
                    "Desktop colors unavailable. Using default colors.".into()
                } else {
                    message
                }
            }));
        let error = open_error.clone();
        let header = row()
            .flex_none()
            .gap(12_f32)
            .child(div().flex_none().text_size(24_f32).child(title))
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
            settings::editor(edits, section)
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
        .on_resized(move |w, h| {
            narrow.set_if_changed(w < 1024.);
            rail.set_if_changed(w < 800.);
            short.set_if_changed(h < 880.);
        })
        .dyn_style(|s| {
            let c = color_scheme();
            s.bg(c.surface).text_color(c.on_surface)
        })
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
                .py(24_f32)
                .dyn_style(move |s| s.px(if narrow.get() { 16_f32 } else { 28_f32 }))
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

fn info() -> Div {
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
                .dyn_style(|s| s.bg(color_scheme().secondary_container))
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
                .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                .child("Apache License 2.0"),
        )
        .child(text(move || error.get()))
}
