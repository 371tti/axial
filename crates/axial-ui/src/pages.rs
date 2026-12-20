//! Standalone Axial pages. The executable owns config.yaml and applies edits.
use anti_webui::prelude::*;
use anti_webui_md3e::{
    ColorScheme,
    components::{
        ButtonSize, ButtonStyle, SliderStyle, button, connected_button_group, styled_slider,
        text_button,
    },
};
use axial_management::Palette;
use std::{process::Command, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Info,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub relative: bool,
    pub accent: Option<[f64; 3]>,
    pub easing: [f32; 4],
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
    edit: impl Fn(Edit) -> Result<Preferences, String> + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    register_fonts()?;
    App::new()
        .app_id("axial")
        .title("Axial")
        .size(680, 560)
        .run(move || view(page, edit))
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn view(page: Page, edit: impl Fn(Edit) -> Result<Preferences, String> + 'static) -> Div {
    let edit = Rc::new(edit);
    let loaded = edit(None);
    let initial = loaded.as_ref().ok().copied();
    let base = signal(initial);
    let relative = signal(initial.is_some_and(|v| v.relative));
    let accent = signal(initial.and_then(|v| v.accent));
    let points = initial
        .map_or_else(|| axial_wm::AnimationConfig::default().easing, |v| v.easing)
        .map(signal);
    let message = signal(loaded.err().unwrap_or_default());
    let mut palette = Palette::default();
    if !relative.get()
        && let Some(rgb) = accent.get()
    {
        palette.accent = rgb;
    }
    let c = scheme(palette);
    anti_webui_md3e::set_color_scheme(c);
    let page = signal(page);
    let tabs = connected_button_group(
        ["Info", "Settings"],
        ButtonStyle::tonal().size(ButtonSize::Small),
        move |i| (page.get() == Page::Settings) == (i == 1),
        move |i| page.set(if i == 0 { Page::Info } else { Page::Settings }),
    );
    let apply = move |save| {
        let change = if save {
            let Some(old) = base.get() else {
                return message.set("Reload a valid configuration before saving.".into());
            };
            Some((
                old,
                Preferences {
                    relative: relative.get(),
                    accent: accent.get(),
                    easing: points.map(|v| v.get()),
                },
            ))
        } else {
            None
        };
        match edit(change) {
            Ok(prefs) => {
                base.set(Some(prefs));
                relative.set(prefs.relative);
                accent.set(prefs.accent);
                for (point, value) in points.into_iter().zip(prefs.easing) {
                    point.set(value);
                }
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
    div()
        .size_full()
        .bg(c.surface)
        .text_color(c.on_surface)
        .font_family(FONT)
        .text_size(15_f32)
        .flex()
        .flex_col()
        .items_center()
        .overflow_y_scroll()
        .p(20_f32)
        .child(
            div()
                .flex_none()
                .w_full()
                .max_w(620.0)
                .flex()
                .flex_col()
                .gap(18_f32)
                .child(
                    row()
                        .gap(10_f32)
                        .child(div().flex_1().child(dyn_view(move || {
                            if page.get() == Page::Info {
                                div()
                                    .text_color(c.on_surface_variant)
                                    .child(concat!("Version ", env!("CARGO_PKG_VERSION")))
                            } else {
                                div().child(img(LOGO).w(120.).h(32.))
                            }
                        })))
                        .child(tabs),
                )
                .child(dyn_view(move || {
                    if page.get() == Page::Info {
                        return info(c);
                    }
                    let reload = apply.clone();
                    let save = apply.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(12_f32)
                        .child(colors(c, relative, accent))
                        .child(easing(c, points))
                        .child(
                            row()
                                .gap(8_f32)
                                .child(
                                    div()
                                        .flex_1()
                                        .text_color(c.on_surface_variant)
                                        .child(text(move || message.get())),
                                )
                                .child(text_button("Reload").on_click(move |_| reload(false)))
                                .child(button("Save").on_click(move |_| save(true))),
                        )
                })),
        )
}

fn card(c: ColorScheme, title: &'static str, control: Div) -> Div {
    let heading = div().flex_1().text_size(18_f32).child(title);
    div()
        .flex()
        .flex_col()
        .bg(c.surface_container)
        .p(18_f32)
        .rounded(22_f32)
        .gap(12_f32)
        .child(row().flex_wrap().gap(8_f32).child(heading).child(control))
}

fn colors(c: ColorScheme, relative: Signal<bool>, accent: Signal<Option<[f64; 3]>>) -> Div {
    let mut swatches = row().gap(8_f32).flex_wrap();
    for color in [
        None,
        Some([0.48, 0.65, 1.]),
        Some([0.75, 0.62, 1.]),
        Some([1., 0.58, 0.68]),
        Some([1., 0.74, 0.45]),
        Some([0.41, 0.87, 0.66]),
    ] {
        let [r, g, b] = color.unwrap_or(Palette::default().accent);
        let dot = row()
            .justify_center()
            .rounded(19_f32)
            .size(38.0)
            .bg(Color::new(r as f32, g as f32, b as f32, 1.))
            .text_size(20_f32)
            .text_color(rgb(0x17202b))
            .child(text(move || {
                if !relative.get() && accent.get() == color {
                    "✓"
                } else {
                    ""
                }
            }))
            .on_click(move |_| {
                relative.set(false);
                accent.set(color);
            });
        swatches = swatches.child(dot);
    }
    let modes = connected_button_group(
        ["Fixed", "Desktop"],
        ButtonStyle::tonal().size(ButtonSize::ExtraSmall),
        move |i| relative.get() == (i == 1),
        move |i| relative.set(i == 1),
    );

    card(c, "Accent color", modes).child(swatches)
}

fn easing(c: ColorScheme, points: [Signal<f32>; 4]) -> Div {
    let mut sliders = div().flex().flex_col().flex_1().min_w(218.0);
    for (i, point) in points.into_iter().enumerate() {
        let range = if i % 2 == 0 { 0.0..=1.0 } else { -1.0..=2.0 };
        sliders = sliders.child(
            row()
                .gap(10_f32)
                .child(["X1", "Y1", "X2", "Y2"][i])
                .child(styled_slider(point, SliderStyle::new().range(range).track(6.0)).flex_1())
                .child(
                    div()
                        .w(49.0)
                        .child(text(move || format!("{:.2}", point.get()))),
                ),
        );
    }
    let curve = svg()
        .view_box(-4., -24., 168., 148.)
        .w(174.)
        .h(160.)
        .child(
            svg::path("M0 0 H160 V100 H0 Z M0 100 L160 0")
                .stroke(c.outline_variant)
                .stroke_width(1.0_f32)
                .fill_none(),
        )
        .child(
            svg::path(move || {
                let [x1, y1, x2, y2] = points.map(|v| v.get());
                format!(
                    "M0 100 C{} {} {} {} 160 0",
                    160. * x1,
                    100. - 100. * y1,
                    160. * x2,
                    100. - 100. * y2
                )
            })
            .stroke(c.primary)
            .stroke_width(3.0_f32)
            .fill_none(),
        );

    let reset = text_button("Reset").on_click(move |_| {
        for (point, value) in points
            .into_iter()
            .zip(axial_wm::AnimationConfig::default().easing)
        {
            point.set(value);
        }
    });
    card(c, "Animation easing", reset)
        .child(row().flex_wrap().gap(22_f32).child(curve).child(sliders))
}

fn info(c: ColorScheme) -> Div {
    let error = signal(String::new());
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
                    if let Err(e) = Command::new("xdg-open")
                        .arg("https://github.com/371tti/axial")
                        .spawn()
                    {
                        error.set(e.to_string());
                    }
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
