//! Standalone Axial pages and their config.yaml editor.
use crate::theme::{foreground, paint};
use anti_webui::prelude::*;
use anti_webui_md3e::{
    ColorScheme, color_scheme,
    components::{
        ButtonStyle, SliderStyle, icon_button, sized_icon, styled_button, styled_slider,
        text_button,
    },
    icons,
    typography::FONT_FAMILY,
};
use axial_config::{Config as Preferences, Ime, Theme, edit};
use axial_management::{Length, Palette};

mod instance;
mod live;
mod settings;
pub use settings::global::global_shortcuts;
use std::{
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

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
    Layout,
    Startup,
    Scheduling,
    Shaders,
    Info,
}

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
        Page::Scheduling => ("描画の同期", "scheduling"),
        Page::Graphics | Page::Layout | Page::Startup => {
            ("複数の物理出力", "multiple-physical-outputs")
        }
        Page::Shaders => ("枠とグリッドのシェーダー", "border-and-grid-shaders"),
        Page::Info => unreachable!("the Info page links to the project and has no settings guide"),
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
    Ok(())
}

fn save_file(path: &Path, original: &Preferences, next: &Preferences) -> Result<(), String> {
    edit::save(path, original, next, |file| {
        crate::query_axial([
            "--check-config".as_ref(),
            "--config".as_ref(),
            file.as_os_str(),
        ])?;
        Ok(())
    })
    .map_err(|e| e.to_string())
}

pub fn run(page: Page, path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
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
            view(page, live::Source::File(signal(path)))
        })
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

const CATEGORIES: &[&[Page]] = &[
    &[
        Page::Appearance,
        Page::Motion,
        Page::Viewport,
        Page::Graphics,
    ],
    &[Page::Keyboard, Page::Shortcuts, Page::Seats],
    &[Page::Programs, Page::Session, Page::Remote],
    &[Page::Info],
];

const GRAPHICS: [Page; 4] = [Page::Layout, Page::Startup, Page::Scheduling, Page::Shaders];

impl Page {
    fn parent(self) -> Option<Self> {
        GRAPHICS.contains(&self).then_some(Self::Graphics)
    }

    fn matches(self, query: &str) -> bool {
        let (name, hint, _) = self.details();
        let terms = match self {
            Self::Scheduling => "immediate spread batch hybrid priority",
            Self::Shortcuts => "global shortcuts portal permissions RD MCP",
            Self::Viewport => "position size placement fps thumbnails",
            Self::Keyboard => {
                "variant model xkb input method fcitx5 ibus share input state shareinputstate=no"
            }
            Self::Programs => {
                "screenshot media shortcuts command palette single-seat compatibility single_seat_apps konsole qt"
            }
            Self::Session => "title bars decorations xwayland",
            Self::Appearance => "accent radius",
            _ => "",
        };
        [name, hint, terms]
            .iter()
            .any(|s| s.to_lowercase().contains(query))
    }

    fn details(self) -> (&'static str, &'static str, &'static icons::Symbol) {
        use Page::*;
        match self {
            Appearance => ("Appearance", "Theme, colors and borders", icons::PALETTE),
            Motion => ("Motion", "Duration and easing", icons::ANIMATION),
            Viewport => (
                "Viewport",
                "Grid, zoom and new windows",
                icons::DESKTOP_WINDOWS,
            ),
            Graphics => ("Graphics", "Displays, GPU and scheduling", icons::MEMORY),
            Layout => (
                "Arrange displays",
                "Position and rotate connected displays",
                icons::MONITOR,
            ),
            Startup => (
                "GPU and startup",
                "Rendering device, refresh rate and subpixel layout",
                icons::MEMORY,
            ),
            Scheduling => (
                "Scheduling",
                "Frame callbacks, margins, sync and priorities",
                icons::SCHEDULE,
            ),
            Shaders => (
                "Shaders",
                "Custom window borders, viewport and grid",
                icons::CODE,
            ),
            Keyboard => ("Keyboard", "Layout, repeat and IME", icons::KEYBOARD),
            Shortcuts => (
                "Shortcuts",
                "Global and window shortcuts",
                icons::KEYBOARD_ALT,
            ),
            Seats => ("Input seats", "Keyboards and pointers", icons::MOUSE),
            Programs => ("Applications", "Terminal and launch commands", icons::APPS),
            Session => ("Session", "Shell, clipboard and X11", icons::SETTINGS),
            Remote => (
                "Remote access",
                "Remote desktop and MCP",
                icons::SCREEN_SHARE,
            ),
            Info => ("Info", "Version and project", icons::INFO),
        }
    }
}

fn sidebar(
    page: Signal<Page>,
    menu: Signal<bool>,
    path: Option<PathBuf>,
    error: SharedSignal<String>,
) -> Div {
    let query = signal(String::new());
    let select = move |id| {
        page.set(id);
        menu.set(false);
        query.set(String::new());
    };
    let search = row()
        .flex_none()
        .h(48.)
        .gap(12_f32)
        .pl(16_f32)
        .pr(4_f32)
        .rounded(24_f32)
        .dyn_style(|s| s.bg(color_scheme().surface_container_high))
        .child(sized_icon(icons::SEARCH, 22.).dyn_style(|s| s.text_color(color_scheme().primary)))
        .child(
            text_input()
                .value(query)
                .placeholder("Search settings")
                .flex_1()
                .min_w(0.)
                .h_full()
                .dyn_style(|s| s.caret_color(color_scheme().primary))
                .on_submit(move |text| {
                    let needle = text.trim().to_lowercase();
                    if needle.is_empty() {
                        return;
                    }
                    let pages = || {
                        CATEGORIES
                            .iter()
                            .copied()
                            .chain([GRAPHICS.as_slice()])
                            .flatten()
                            .copied()
                    };
                    if let Some(id) = pages()
                        .find(|id| id.details().0.to_lowercase().starts_with(&needle))
                        .or_else(|| pages().find(|id| id.matches(&needle)))
                    {
                        select(id);
                    }
                })
                .on_key_down(move |e| {
                    if e.key == Key::Named(NamedKey::Escape) {
                        e.prevent_default();
                        query.set(String::new());
                    }
                }),
        )
        .child(dyn_view(move || {
            if query.get().is_empty() {
                return div().hidden();
            }
            icon_button(icons::CLOSE).on_click(move |_| query.set(String::new()))
        }));
    let categories = dyn_view(move || {
        let needle = query.get().trim().to_lowercase();
        let searching = !needle.is_empty();
        let mut content = div().flex().flex_col().gap(14_f32);
        let mut found = false;
        for (index, group) in CATEGORIES
            .iter()
            .copied()
            .chain(searching.then_some(GRAPHICS.as_slice()))
            .enumerate()
        {
            let mut list = div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(3_f32)
                .rounded(18_f32)
                .overflow_clip();
            let mut empty = true;
            for &id in group {
                let (label, hint, icon) = id.details();
                if searching && !id.matches(&needle) {
                    continue;
                }
                empty = false;
                let active = move || {
                    let current = page.get();
                    current == id || (!searching && current.parent() == Some(id))
                };
                let item = row()
                    .flex_none()
                    .min_h(58.)
                    .px(16_f32)
                    .py(8_f32)
                    .gap(14_f32)
                    .focusable()
                    .cursor(CursorIcon::Pointer)
                    .transition(Transition::ms(140).ease_out())
                    .sheet(move || {
                        let c = color_scheme();
                        let bg = if active() {
                            c.secondary_container
                        } else {
                            c.surface_container
                        };
                        Rc::new(
                            Sheet::new(|s| s.bg(bg).rounded(if active() { 18_f32 } else { 5_f32 }))
                                .hover(|s| s.bg(bg.mix(c.on_surface, 0.08)))
                                .focus_visible(|s| {
                                    s.outline(2_f32)
                                        .outline_offset(-2_f32)
                                        .outline_color(c.primary)
                                }),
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
                                let accent = match index {
                                    1 => c.tertiary,
                                    2 => c.secondary,
                                    _ => c.primary,
                                };
                                s.bg(accent).text_color(foreground(accent))
                            })
                            .child(sized_icon(icon, 21.).dyn_style(move |s| {
                                s.font_axis(b"FILL", if active() { 1. } else { 0. })
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(0.)
                            .gap(4_f32)
                            .text_size(15_f32)
                            .child(label)
                            .child(
                                div()
                                    .text_size(12_f32)
                                    .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                                    .child(hint),
                            ),
                    )
                    .on_click(move |_| select(id));
                list = list.child(item);
            }
            if !empty {
                found = true;
                content = content.child(list);
            }
        }
        if !found {
            return div().p(16_f32).child("No matching pages");
        }
        content
    });
    let mut body = div()
        .flex()
        .flex_col()
        .gap(16_f32)
        .size_full()
        .child(search)
        .child(
            div()
                .flex_1()
                .min_h(0.)
                .mr(-12_f32)
                .pr(12_f32)
                .overflow_y_scroll()
                .child(categories),
        );
    if let Some(path) = path {
        let status = error.clone();
        body = body.child(
            styled_button(
                "Edit config.yaml",
                ButtonStyle::text().icon(icons::EDIT_DOCUMENT),
            )
            .on_click(move |_| {
                if !path.exists() {
                    return status.set("Change a setting to create the file first.".into());
                }
                open(path.clone(), status.clone());
            }),
        );
    }
    body.child(dyn_view(move || {
        let message = error.get();
        if message.is_empty() {
            return div().hidden();
        }
        div()
            .flex_none()
            .text_size(13_f32)
            .dyn_style(|s| s.text_color(color_scheme().error))
            .child(message)
    }))
}

pub fn preview(page: Page, sample: Preferences) -> Div {
    view(signal(page), live::Source::Sample(signal(Rc::new(sample))))
}

fn view(page: Signal<Page>, source: live::Source) -> Div {
    let edits = live::Draft::new(source);
    let palette = edits.palette;
    crate::theme::follow(move || palette.get().unwrap_or_default());
    let compact = signal(false);
    let menu = signal(false);
    let open_error = shared_signal(String::new());
    let navigation = sidebar(page, menu, source.path(), open_error.clone());
    let ready = memo(move || edits.loaded());
    let panel = move |(section, ready): (Page, bool)| {
        let title = section.details().0;
        let dialog_height = signal(0_f32);
        let panel = div()
            .absolute()
            .top(0.)
            .left(0.)
            .size_full()
            .flex()
            .flex_col()
            .gap(24_f32)
            .on_resized(move |_, height| dialog_height.set_if_changed(height));
        let mut header = row()
            .flex_none()
            .min_h(48.)
            .gap(16_f32)
            .child(dyn_view(move || {
                if let Some(parent) = section.parent() {
                    icon_button(icons::ARROW_BACK).on_click(move |_| page.set(parent))
                } else if compact.get() {
                    icon_button(icons::ARROW_BACK).on_click(move |_| menu.set(true))
                } else {
                    div().hidden()
                }
            }))
            .child(div().flex_none().text_size(24_f32).child(title));
        if section == Page::Info {
            return panel
                .child(header)
                .child(div().flex_1().min_h(0.).overflow_y_scroll().child(info()));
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
        header = header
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
            settings::editor(edits, section, page, dialog_height)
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
        .on_resized(move |w, _| {
            compact.set_if_changed(w < 852.);
            if w >= 852. {
                menu.set_if_changed(false);
            }
        })
        .dyn_style(|s| {
            let c = color_scheme();
            s.bg(c.surface).text_color(c.on_surface)
        })
        .font_family(FONT_FAMILY)
        .text_size(15_f32)
        .child(
            navigation
                .flex_none()
                .py(24_f32)
                .px(16_f32)
                .dyn_style(move |s| {
                    if !compact.get() {
                        s.w(308.)
                    } else if menu.get() {
                        s.w_full()
                    } else {
                        s.hidden()
                    }
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w(0.)
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .py(24_f32)
                .dyn_style(move |s| {
                    if menu.get() && compact.get() {
                        s.hidden()
                    } else {
                        s.px(if compact.get() { 20_f32 } else { 32_f32 })
                    }
                })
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
        .child(
            div()
                .text_size(22_f32)
                .child(concat!("Axial  ", env!("CARGO_PKG_VERSION"))),
        )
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
