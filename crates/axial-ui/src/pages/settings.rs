use super::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Draft {
    pub base: Signal<Option<Preferences>>,
    pub values: Signal<Option<Preferences>>,
    pub message: Signal<String>,
}

impl Draft {
    pub fn get(self) -> Preferences {
        self.values.get().expect("loaded settings")
    }

    fn change(self, update: impl FnOnce(&mut Preferences)) {
        let mut next = self.values.get_untracked().expect("loaded settings");
        update(&mut next);
        self.values.set(Some(next));
        self.message
            .set(if self.base.get_untracked() == Some(next) {
                String::new()
            } else {
                "Unsaved changes".into()
            });
    }
}

pub(super) fn editor(c: ColorScheme, prefs: Draft, section: Page) -> Div {
    let mut body = div().flex().flex_col().w_full().gap(14_f32);
    if section != Page::Keyboard {
        body = body.child(preview(c, prefs));
    }
    let controls = match section {
        Page::Appearance => colors(c, prefs),
        Page::Motion => easing(c, prefs),
        Page::Viewport => viewport(c, prefs),
        Page::Keyboard => keyboard(c, prefs),
        Page::Info => unreachable!("Info has no editor"),
    };
    div()
        .flex_1()
        .min_h(0.0)
        .overflow_y_scroll()
        .child(body.child(controls))
}

fn card(c: ColorScheme) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .bg(c.surface_container)
        .p(14_f32)
        .rounded(20_f32)
        .gap(6_f32)
}

fn group(
    labels: &'static [&'static str],
    selected: impl Fn(usize) -> bool + 'static,
    choose: impl Fn(usize) + 'static,
) -> Div {
    connected_button_group(
        labels.iter().copied(),
        ButtonStyle::tonal().size(ButtonSize::ExtraSmall),
        selected,
        choose,
    )
}

// Only the field owns incomplete text. The preview and Save always use the committed draft.
fn entry(
    draft: Draft,
    read: impl Fn(Preferences) -> String + 'static,
    commit: impl Fn(&str) -> Result<(), String> + 'static,
) -> TextInput {
    let c = anti_webui_md3e::color_scheme();
    let input = node_ref();
    let first_click = signal(true);
    let value = signal(String::new());
    let current = memo(move || read(draft.get()));
    effect(move || value.set_if_changed(current.get()));
    text_input()
        .node_ref(input)
        .value(value)
        .w(82.)
        .h(32.)
        .px(8_f32)
        .rounded(8_f32)
        .bg(c.surface)
        .text_color(c.on_surface)
        .caret_color(c.primary)
        .border(1_f32)
        .border_color(c.outline_variant)
        .focused(move |s| s.border_color(c.primary))
        .on_submit(move |_| input.blur())
        .on_pointer_down(move |e| {
            if first_click.get_untracked() && e.button == Some(PointerButton::Primary) {
                let text = value.get_untracked();
                input.set_text(&text, (0, text.len()));
            }
            first_click.set(false);
        })
        .on_key_down(move |e| {
            first_click.set(false);
            if e.key == Key::Named(NamedKey::Escape) {
                e.prevent_default();
                value.set(current.get());
                input.blur();
            }
        })
        .on_focus_change(move |focused| {
            let text = value.get_untracked();
            first_click.set(focused);
            if !focused && text != current.get() {
                if let Err(error) = commit(text.trim()) {
                    draft.message.set(error);
                }
                value.set(current.get());
            }
        })
}

#[derive(Clone, Copy)]
enum Scale {
    Channel,
    CurveX,
    CurveY,
    Percent(f32),
    Duration,
    Delay,
    Rate,
}

fn slider(
    draft: Draft,
    label: &'static str,
    scale: Scale,
    read: impl Fn(Preferences) -> f64 + Copy + 'static,
    write: impl Fn(&mut Preferences, f64) + Copy + 'static,
) -> Div {
    // Sliders cover common values. Text input also accepts overshoot and longer repeat delays.
    let (range, unit) = match scale {
        Scale::Channel => (0.0..=255.0, ""),
        Scale::CurveX => (0.0..=1.0, ""),
        Scale::CurveY => (-1.0..=2.0, ""),
        Scale::Percent(min) => (min..=100., "%"),
        Scale::Duration => (0.0..=2000., "ms"),
        Scale::Delay => (0.0..=1500., "ms"),
        Scale::Rate => (0.0..=100., "keys/s"),
    };
    let curve = matches!(scale, Scale::CurveX | Scale::CurveY);
    let value = Binding::new(
        move || read(draft.get()) as f32,
        move |v: f32| {
            let v = if curve {
                (v * 100.).round() / 100.
            } else {
                v.round()
            };
            draft.change(|p| write(p, v.into()));
        },
    );
    let min = f64::from(*range.start());
    let max = f64::from(*range.end());
    let field = entry(
        draft,
        move |p| {
            let n = read(p);
            if curve {
                (n as f32).to_string()
            } else if matches!(scale, Scale::Percent(_)) {
                ((n * 10000.).round() / 10000.).to_string()
            } else {
                n.to_string()
            }
        },
        move |text| {
            let n = text
                .parse::<f64>()
                .map_err(|_| format!("{label} needs a number."))?;
            let valid = match scale {
                Scale::CurveY => (n as f32).is_finite(),
                Scale::Delay | Scale::Rate => (0.0..=f64::from(i32::MAX)).contains(&n),
                _ => (min..=max).contains(&n),
            };
            if !valid {
                return Err(format!("{label} is out of range."));
            }
            if !curve && !matches!(scale, Scale::Percent(_)) && n.fract() != 0. {
                return Err(format!("{label} needs a whole number."));
            }
            draft.change(|p| write(p, n));
            Ok(())
        },
    );
    let r = row()
        .gap(10_f32)
        .child(
            div()
                .w(if unit.is_empty() { 26. } else { 118. })
                .child(label),
        )
        .child(
            styled_slider(value, SliderStyle::new().range(range).track(6.0))
                .flex_1()
                .min_w(40.0),
        )
        .child(field);
    if unit.is_empty() {
        r
    } else {
        r.child(div().w(50.).text_size(13_f32).child(unit))
    }
}

fn colors(c: ColorScheme, draft: Draft) -> Div {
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
        swatches = swatches.child(
            row()
                .justify_center()
                .rounded(17_f32)
                .size(34.0)
                .bg(Color::new(r as f32, g as f32, b as f32, 1.))
                .text_size(18_f32)
                .text_color(rgb(0x17202b))
                .child(text(move || {
                    let p = draft.get();
                    if !p.relative && p.accent == color {
                        "✓"
                    } else {
                        ""
                    }
                }))
                .on_click(move |_| {
                    draft.change(|p| {
                        p.relative = false;
                        p.accent = color;
                    })
                }),
        );
    }
    let modes = group(
        &["Fixed", "Desktop"],
        move |i| draft.get().relative == (i == 1),
        move |i| draft.change(|p| p.relative = i == 1),
    );
    let relative = memo(move || draft.get().relative);
    let options = row()
        .gap(10_f32)
        .flex_wrap()
        .child("Accent")
        .child(swatches)
        .child(div().flex_1())
        .child(modes);
    card(c).child(options).child(dyn_view(move || {
        if relative.get() {
            return div()
                .text_color(c.on_surface_variant)
                .child("Uses the desktop color scheme and accent when available.");
        }
        let mut channels = div().flex().flex_col().gap(4_f32);
        for (i, label) in ["R", "G", "B"].into_iter().enumerate() {
            channels = channels.child(slider(
                draft,
                label,
                Scale::Channel,
                move |p| (p.accent.unwrap_or(Palette::default().accent)[i] * 255.).round(),
                move |p, v| p.accent.get_or_insert(Palette::default().accent)[i] = v / 255.,
            ));
        }
        channels
    }))
}

fn easing(c: ColorScheme, draft: Draft) -> Div {
    let mut sliders = div().flex().flex_col().flex_1().min_w(220.);
    for (i, label) in ["X1", "Y1", "X2", "Y2"].into_iter().enumerate() {
        let scale = if i % 2 == 0 {
            Scale::CurveX
        } else {
            Scale::CurveY
        };
        sliders = sliders.child(slider(
            draft,
            label,
            scale,
            move |p| p.animation.easing[i].into(),
            move |p, v| p.animation.easing[i] = v as f32,
        ));
    }
    let curve = svg()
        .view_box(-4., -30., 168., 160.)
        .w(178.)
        .h(160.)
        .child(
            svg::path("M0 0 H160 V100 H0 Z M0 100 L160 0")
                .stroke(c.outline_variant)
                .stroke_width(1_f32)
                .fill_none(),
        )
        .child(
            svg::path(move || {
                let [x1, y1, x2, y2] = draft.get().animation.easing;
                format!(
                    "M0 100 C{} {} {} {} 160 0",
                    160. * x1,
                    100. - 100. * y1,
                    160. * x2,
                    100. - 100. * y2
                )
            })
            .stroke(c.primary)
            .stroke_width(3_f32)
            .fill_none(),
        );
    let reset = text_button("Reset").on_click(move |_| {
        draft.change(|p| p.animation.easing = AnimationConfig::default().easing)
    });
    card(c)
        .child(
            row()
                .child(div().flex_1().text_size(17_f32).child("Animation easing"))
                .child(reset),
        )
        .child(row().gap(20_f32).flex_wrap().child(curve).child(sliders))
        .child(slider(
            draft,
            "Duration",
            Scale::Duration,
            |p| p.animation.duration_ms.into(),
            |p, v| p.animation.duration_ms = v as u16,
        ))
}

fn viewport(c: ColorScheme, draft: Draft) -> Div {
    const SIZES: [[Length; 2]; 3] = [
        [Length::Vw(50), Length::Vh(100)],
        [Length::Vw(75), Length::Vh(100)],
        [Length::Full; 2],
    ];
    const RATES: [Option<u8>; 5] = [None, Some(0), Some(15), Some(30), Some(60)];
    let sizes = group(
        &["Half", "Wide", "Full"],
        move |i| draft.get().initial_size == SIZES[i],
        move |i| draft.change(|p| p.initial_size = SIZES[i]),
    );
    let fps = group(
        &["Normal", "Pause", "15", "30", "60"],
        move |i| draft.get().thumbnail_fps == RATES[i],
        move |i| draft.change(|p| p.thumbnail_fps = RATES[i]),
    );
    let size = move |axis: usize| {
        entry(
            draft,
            move |p| p.initial_size[axis].to_string(),
            move |text| {
                let n = Length::parse(text)?;
                draft.change(|p| p.initial_size[axis] = n);
                Ok(())
            },
        )
    };
    let rate = entry(
        draft,
        |p| {
            p.thumbnail_fps
                .map_or_else(|| "Normal".into(), |n| n.to_string())
        },
        move |text| {
            let n = if text.eq_ignore_ascii_case("normal") {
                None
            } else {
                Some(
                    text.parse()
                        .map_err(|_| "Use Normal or a frame rate of 0–255.")?,
                )
            };
            draft.change(|p| p.thumbnail_fps = n);
            Ok(())
        },
    );
    card(c)
        .child(slider(
            draft,
            "Mod zoom",
            Scale::Percent(5.),
            |p| p.animation.mod_zoom * 100.,
            |p, v| p.animation.mod_zoom = v / 100.,
        ))
        .child(slider(
            draft,
            "Grid opacity",
            Scale::Percent(0.),
            |p| f64::from(p.animation.grid_opacity) * 100.,
            |p, v| p.animation.grid_opacity = (v / 100.) as f32,
        ))
        .child(
            row()
                .gap(12_f32)
                .flex_wrap()
                .child(div().w(116.).child("New window"))
                .child(size(0))
                .child("×")
                .child(size(1))
                .child(div().flex_1())
                .child(sizes),
        )
        .child(
            div()
                .text_size(13_f32)
                .text_color(c.on_surface_variant)
                .child("Width × height in grid cells, px, vw, vh or full."),
        )
        .child(
            row()
                .gap(12_f32)
                .flex_wrap()
                .mt(10_f32)
                .child(div().w(116.).child("Thumbnail FPS"))
                .child(rate)
                .child(div().flex_1())
                .child(fps),
        )
        .child(
            div()
                .text_color(c.on_surface_variant)
                .text_size(13_f32)
                .child("Only windows outside the normal viewport are throttled."),
        )
}

fn keyboard(c: ColorScheme, draft: Draft) -> Div {
    card(c)
        .child(slider(
            draft,
            "Repeat delay",
            Scale::Delay,
            |p| p.repeat_delay_ms.into(),
            |p, v| p.repeat_delay_ms = v as i32,
        ))
        .child(slider(
            draft,
            "Repeat rate",
            Scale::Rate,
            |p| p.repeat_rate.into(),
            |p, v| p.repeat_rate = v as i32,
        ))
        .child(
            div()
                .text_color(c.on_surface_variant)
                .child("A rate of 0 turns off key repeat."),
        )
}

// Only request frames while the sample window is in flight. A replay supersedes the previous run.
fn tick(start: Signal<Instant>, run: Instant, position: Signal<f32>, animation: AnimationConfig) {
    request_frame(move |now| {
        if !start.is_alive() || start.get_untracked() != run {
            return;
        }
        if let Some(sample) = animation.sample(run, now) {
            position.set(sample.value());
            tick(start, run, position, animation);
        } else {
            position.set(1.);
        }
    });
}

fn preview(c: ColorScheme, draft: Draft) -> Div {
    let desktop = std::cell::LazyCell::new(|| {
        let palette = shared_signal(None);
        let portal = palette.clone();
        std::thread::spawn(move || {
            portal.set(Some(axial_wm::desktop_palette().map_err(|e| e.to_string())))
        });
        palette
    });
    let start = signal(Instant::now());
    let position = signal(1_f32);
    let play = move |slow: bool| {
        let mut animation = draft.get().animation;
        if slow {
            animation.duration_ms *= 4;
        }
        let now = Instant::now();
        start.set(now);
        position.set(0.);
        tick(start, now, position, animation);
    };
    let motion = memo(move || {
        let a = draft.get().animation;
        (a.easing, a.duration_ms)
    });
    let initial = std::cell::Cell::new(true);
    effect(move || {
        motion.get();
        if !initial.replace(false) {
            set_timeout(Duration::from_millis(160), move || play(false));
        }
    });
    let scene = memo(move || {
        let p = draft.get();
        (
            p.relative,
            p.accent,
            p.animation.mod_zoom,
            p.animation.grid_opacity,
        )
    });
    let sample = div().flex_1().min_w(245.0).child(dyn_view(move || {
        let (relative, accent, zoom, opacity) = scene.get();
        let palette = if relative {
            match desktop.get() {
                Some(Ok(value)) => value,
                Some(Err(reason)) => {
                    return div()
                        .text_color(c.error)
                        .child(text(format!("Desktop colors unavailable. {reason}")));
                }
                None => return div().child("Reading desktop colors…"),
            }
        } else {
            axial_wm::fixed_palette(accent)
        };
        scene_view(scheme(palette), zoom, opacity, position)
    }));
    let controls = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(5_f32)
        .child(button("Replay").on_click(move |_| play(false)))
        .child(text_button("0.25× speed").on_click(move |_| play(true)));
    card(c).child(row().flex_wrap().gap(10_f32).child(sample).child(controls))
}

fn scene_view(c: ColorScheme, zoom: f64, opacity: f32, position: Signal<f32>) -> Div {
    use std::fmt::Write;
    let mut grid = String::new();
    let step = (22. * zoom).max(5.);
    for i in -((300. / step) as i32)..=((300. / step) as i32) {
        let d = f64::from(i) * step;
        write!(grid, "M{} 0v144", 300. + d).expect("grid path");
        if d.abs() < 72. {
            write!(grid, "M0 {}h600", 72. + d).expect("grid path");
        }
    }
    let frame = svg::rect(
        300. * (1. - zoom),
        72. * (1. - zoom),
        600. * zoom,
        144. * zoom,
    )
    .stroke(c.primary.with_alpha(0.56))
    .stroke_width(1.2_f32)
    .fill_none();
    let pane = move |active: bool| {
        let x = move || {
            if active {
                300. + (f64::from(position.get()) * 300. - 230.) * zoom
            } else {
                300. - 64. * zoom
            }
        };
        let y = if active {
            72. - 36. * zoom
        } else {
            72. - 50. * zoom
        };
        let window = svg::path(move || {
            format!(
                "M{} {y}h{}v{}h{}Z",
                x(),
                160. * zoom,
                88. * zoom,
                -160. * zoom
            )
        })
        .fill(c.surface_container_high)
        .stroke(if active { c.primary } else { c.outline_variant })
        .stroke_width(2_f32);
        let lines = svg::path(move || {
            let left = x() + 16. * zoom;
            format!(
                "M{left} {}h{}M{left} {}h{}M{left} {}h{}",
                y + 22. * zoom,
                50. * zoom,
                y + 46. * zoom,
                108. * zoom,
                y + 61. * zoom,
                80. * zoom
            )
        })
        .stroke(if active {
            c.primary.with_alpha(0.66)
        } else {
            c.outline_variant
        })
        .stroke_width(4_f32)
        .fill_none();
        (window, lines)
    };
    let (bg, background_lines) = pane(false);
    let (fg, lines) = pane(true);
    row().rounded(12_f32).bg(c.surface).child(
        svg()
            .view_box(0., 0., 600., 144.)
            .w_full()
            .aspect_ratio(600. / 144.)
            .child(
                svg::path(grid)
                    .fill_none()
                    .stroke(c.primary.with_alpha(opacity))
                    .stroke_width(1_f32),
            )
            .child(frame)
            .child(bg)
            .child(background_lines)
            .child(fg)
            .child(lines),
    )
}
