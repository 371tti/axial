use super::*;
use anti_webui::core::tree::{NodeId, with_doc};
use axial_config::AnimationConfig;
use std::time::{Duration, Instant};

use super::live::Draft;
mod colors;
mod fields;
mod graphics;
mod layout;
mod programs;
mod remote;
mod seats;
mod xkb;
use colors::colors;

const INSET: f32 = 20.;
const FIELD_WIDTH: f32 = 224.;

pub(super) fn editor(prefs: Draft, section: Page) -> Div {
    let heading = match section {
        Page::Appearance => "Desktop preview",
        Page::Motion => "Window animations",
        Page::Viewport => "Viewport preview",
        Page::Keyboard => "Key repeat",
        Page::Seats => "Physical seats",
        Page::Shortcuts => "General",
        Page::Programs => "Default applications",
        Page::Session => "Desktop integration",
        Page::Remote => "Screen capture",
        Page::Graphics => "Physical displays",
        Page::Shaders => "Custom borders and grid",
        Page::Info => unreachable!("Info has no editor"),
    };
    let mut body = div()
        .flex()
        .flex_col()
        .w_full()
        .gap(12_f32)
        .child(caption(heading));
    if matches!(section, Page::Appearance | Page::Motion | Page::Viewport) {
        body = body.child(preview(prefs, section));
    }
    let controls = match section {
        Page::Appearance => colors(prefs),
        Page::Motion => easing(prefs),
        Page::Viewport => viewport(prefs),
        Page::Keyboard => keyboard(prefs),
        Page::Seats => seats::section(prefs),
        Page::Programs | Page::Session => programs::section(prefs, section),
        Page::Remote => remote::section(prefs),
        Page::Graphics => graphics::section(prefs),
        Page::Shortcuts | Page::Shaders => fields::section(prefs, section),
        Page::Info => unreachable!("Info has no editor"),
    };
    div()
        .flex_1()
        .min_h(0.0)
        .mr(-12_f32)
        .pr(12_f32)
        .overflow_y_scroll()
        .child(body.child(controls))
}

fn caption(label: &'static str) -> Div {
    div()
        .text_size(14_f32)
        .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
        .child(label)
}

fn restart_badge() -> Div {
    badge("Applies when Axial restarts")
}

fn badge(label: &'static str) -> Div {
    row()
        .flex_none()
        .gap(6_f32)
        .px(12_f32)
        .h(28.)
        .rounded(14_f32)
        .text_size(13_f32)
        .dyn_style(|s| {
            let c = color_scheme();
            s.bg(c.secondary_container).text_color(c.on_surface)
        })
        .child(sized_icon(icons::UPDATE, 16.))
        .child(label)
}

fn description(label: impl Into<String>, hint: impl Into<String>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(4_f32)
        .flex_1()
        .min_w(164.)
        .child(label.into())
        .child(
            div()
                .text_size(13_f32)
                .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                .child(hint.into()),
        )
}

fn reset(
    draft: Draft,
    changed: impl Fn(&Preferences, &Preferences) -> bool + 'static,
    restore: impl Fn(&mut Preferences, &Preferences) + Copy + 'static,
) -> Div {
    let dirty = memo(move || changed(&draft.get(), &draft.defaults.get()));
    div().flex_none().size(28.).child(dyn_view(move || {
        if dirty.get() {
            row()
                .size(28.)
                .justify_center()
                .rounded(14_f32)
                .focusable()
                .cursor(CursorIcon::Pointer)
                .sheet(|| {
                    Rc::new(
                        Sheet::default()
                            .hover(|s| s.bg(color_scheme().on_surface.with_alpha(0.12))),
                    )
                })
                .child(sized_icon(icons::RESTART_ALT, 16.))
                .on_click(move |e| {
                    e.stop_propagation();
                    draft.change(|p| restore(p, &draft.defaults.get_untracked()));
                })
        } else {
            div().hidden()
        }
    }))
}

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .dyn_style(|s| s.bg(color_scheme().surface_container))
        .p(INSET)
        .rounded(22_f32)
        .gap(16_f32)
}

fn field_row() -> Div {
    row()
        .flex_none()
        .flex_wrap()
        .gap(12_f32)
        .dyn_style(|s| s.bg(color_scheme().surface_container))
        .rounded(12_f32)
        .px(INSET)
        .py(14_f32)
}

fn dimensions(width: Div, height: Div) -> Div {
    row().gap(12_f32).child(width).child("×").child(height)
}

fn group(
    labels: &[impl AsRef<str>],
    selected: impl Fn(usize) -> bool + Copy + 'static,
    choose: impl Fn(usize) + Copy + 'static,
) -> Div {
    let mut buttons = row().flex_wrap().gap(3_f32);
    for (i, label) in labels.iter().enumerate() {
        let active = memo(move || selected(i));
        let item = row()
            .flex_none()
            .h(40.)
            .relative()
            .dyn_style(move |s| {
                if active.get() {
                    s.pl(27_f32).pr(13_f32)
                } else {
                    s.px(20_f32)
                }
            })
            .justify_center()
            .cursor(CursorIcon::Pointer)
            .focusable()
            .text_size(14_f32)
            .sheet(move || {
                let c = color_scheme();
                Rc::new(
                    Sheet::new(|s| {
                        if active.get() {
                            s.bg(c.primary).text_color(c.on_primary).rounded(20_f32)
                        } else {
                            s.bg(c.surface.mix(c.on_surface, 0.19))
                                .text_color(c.on_surface)
                                .rounded(9_f32)
                        }
                    })
                    .hover(|s| {
                        s.bg(c.primary.mix(c.on_primary, 0.08))
                            .text_color(c.on_primary)
                    }),
                )
            })
            // Keep the same width when the checkmark appears, including in wrapped groups.
            .child(
                div()
                    .absolute()
                    .left(7.)
                    .top(13.)
                    .dyn_style(move |s| s.opacity(if active.get() { 1_f32 } else { 0_f32 }))
                    .child(sized_icon(icons::CHECK, 14.)),
            )
            .child(label.as_ref().to_owned())
            .on_click(move |_| choose(i));
        buttons = buttons.child(item);
    }
    buttons
}

// MD3E exposes submit on the field, but focus belongs to its inner editor.
// Attach to that editor without relying on the number or ordering of wrappers.
fn field_editor(field: View) -> NodeId {
    with_doc(|doc| {
        let mut nodes = vec![field.0];
        while let Some(id) = nodes.pop() {
            let node = doc.get(id).expect("mounted field");
            if node.is_edit() {
                return id;
            }
            nodes.extend_from_slice(&node.children);
        }
        unreachable!("a text field contains an editor");
    })
}

fn watch_editor(field: View, on_focus: impl Fn(bool) + 'static) {
    let id = field_editor(field);
    with_doc(|doc| {
        let node = doc.get_mut(id).expect("mounted editor");
        let focus = node.listeners.focus.take().expect("MD3E focus listener");
        node.listeners.focus = Some(Rc::new(move |focused| {
            focus(focused);
            on_focus(focused);
        }));
    });
}

// Keep incomplete edits local until Enter or blur.
fn entry(
    draft: Draft,
    placeholder: Option<&'static str>,
    read: impl Fn(&Preferences) -> String + 'static,
    commit: impl Fn(&str) -> Result<(), String> + 'static,
) -> Div {
    bound_entry(
        draft.message,
        placeholder,
        move || read(&draft.get()),
        commit,
    )
}

fn bound_entry(
    message: Signal<String>,
    placeholder: Option<&'static str>,
    read: impl Fn() -> String + 'static,
    commit: impl Fn(&str) -> Result<(), String> + 'static,
) -> Div {
    use anti_webui_md3e::components::{TextFieldStyle, outlined_text_field};
    let input = node_ref();
    let current = memo(read);
    let value = signal(String::new());
    effect(move || value.set_if_changed(current.get()));
    let mut style = TextFieldStyle::new().on_submit(move |_| input.blur());
    if let Some(text) = placeholder {
        style = style.placeholder(text);
    }
    let field = outlined_text_field(value, style)
        .w_full()
        .node_ref(input)
        .on_key_down(move |e| {
            if e.key == Key::Named(NamedKey::Escape) {
                e.prevent_default();
                value.set(current.get());
                input.blur();
            }
        })
        .into_view();
    watch_editor(field, move |focused| {
        let text = value.get_untracked();
        if !focused && text != current.get() {
            if let Err(error) = commit(text.trim()) {
                message.set(error);
            }
            value.set(current.get());
        }
    });
    div().flex_none().w(92.).child(field)
}

#[derive(Clone, Copy)]
enum Scale {
    CurveX,
    CurveY,
    Percent(f32),
    Duration,
    Cursor,
    Radius,
    Delay,
    Rate,
}

fn value_label(label: &'static str, restore: Div) -> Div {
    row()
        .flex_none()
        .w(148.)
        .child(div().flex_1().child(label))
        .child(restore)
}

fn slider(
    draft: Draft,
    label: &'static str,
    scale: Scale,
    read: impl Fn(&Preferences) -> f64 + Copy + 'static,
    write: impl Fn(&mut Preferences, f64) + Copy + 'static,
) -> Div {
    // Sliders cover common values. Text input also accepts overshoot and longer repeat delays.
    let (range, unit) = match scale {
        Scale::CurveX => (0.0..=1.0, ""),
        Scale::CurveY => (-1.0..=2.0, ""),
        Scale::Percent(min) => (min..=100., "%"),
        Scale::Duration => (0.0..=2000., "ms"),
        Scale::Cursor => (0.0..=1000., "ms"),
        Scale::Radius => (0.0..=48., "px"),
        Scale::Delay => (0.0..=1500., "ms"),
        Scale::Rate => (0.0..=100., "keys/s"),
    };
    let curve = matches!(scale, Scale::CurveX | Scale::CurveY);
    let value = Binding::new(
        move || read(&draft.get()) as f32,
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
        None,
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
                Scale::Radius => (0.0..=255.).contains(&n),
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
    let restore = reset(
        draft,
        move |p, d| read(p) != read(d),
        move |p, d| write(p, read(d)),
    );
    let mut name = value_label(label, restore);
    if curve {
        name = name.w(54.);
    }
    let controls = row()
        .flex_1()
        .min_w(if curve { 190. } else { 260. })
        .gap(10_f32)
        .child(styled_slider(value, SliderStyle::new().range(range).track(6.0)).flex_1())
        .child(field)
        .children((!curve).then(|| div().w(48.).text_size(13_f32).child(unit)));
    row().flex_wrap().gap(10_f32).child(name).child(controls)
}

fn easing(draft: Draft) -> Div {
    let presets = [
        draft.defaults.get_untracked().animation.easing,
        [0., 0., 1., 1.],
        [0.42, 0., 1., 1.],
        [0., 0., 0.58, 1.],
        [0.42, 0., 0.58, 1.],
        [0.34, 1.56, 0.64, 1.],
    ];
    let presets = group(
        &[
            "Default",
            "Linear",
            "Ease in",
            "Ease out",
            "Ease in-out",
            "Overshoot",
        ],
        move |i| draft.get().animation.easing == presets[i],
        move |i| draft.change(|p| p.animation.easing = presets[i]),
    );
    let mut sliders = div().flex().flex_col().gap(8_f32).flex_1().min_w(296.);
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
    let curve = dyn_view(move || {
        let c = color_scheme();
        svg()
            .view_box(-4., -30., 168., 160.)
            .w(218.)
            .h(200.)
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
            )
    });
    let reset = reset(
        draft,
        |p, d| p.animation.easing != d.animation.easing,
        |p, d| p.animation.easing = d.animation.easing,
    );
    let duration = slider(
        draft,
        "Duration",
        Scale::Duration,
        |p| p.animation.duration_ms.into(),
        |p, v| p.animation.duration_ms = v as u16,
    );
    div()
        .flex()
        .flex_col()
        .gap(3_f32)
        .child(card().py(14_f32).rounded(10_f32).child(duration))
        .child(
            card().rounded(10_f32).child(
                row()
                    .flex_wrap()
                    .gap(6_f32)
                    .child("Easing")
                    .child(reset)
                    .child(div().flex_1())
                    .child(presets),
            ),
        )
        .child(
            card()
                .rounded(10_f32)
                .child(row().gap(26_f32).flex_wrap().child(curve).child(sliders)),
        )
}

fn settings_switch(value: Binding<bool>) -> Div {
    use anti_webui_md3e::{Density, components::switch, density, set_density};
    // The compact track's 1.5 px border rounds separately from the thumb inset.
    let previous = density();
    set_density(Density::Standard);
    let control = switch(value);
    set_density(previous);
    control
}

fn toggle(
    draft: Draft,
    label: &'static str,
    hint: &'static str,
    read: impl Fn(&Preferences) -> bool + Copy + 'static,
    write: impl Fn(&mut Preferences, bool) + Copy + 'static,
) -> Div {
    row()
        .gap(12_f32)
        .child(description(label, hint))
        .child(reset(
            draft,
            move |p, d| read(p) != read(d),
            move |p, d| write(p, read(d)),
        ))
        .child(settings_switch(Binding::new(
            move || read(&draft.get()),
            move |on| draft.change(|p| write(p, on)),
        )))
}

fn viewport(draft: Draft) -> Div {
    const SIZES: [[Length; 2]; 3] = [
        [Length::Vw(50), Length::Vh(100)],
        [Length::Vw(75), Length::Vh(100)],
        [Length::Full; 2],
    ];
    use axial_config::InitialPosition::{Avoid, Cascade, Center};
    let positions = [Center, Cascade, Avoid];
    let position = group(
        &["Center", "Cascade", "Avoid overlap"],
        move |i| draft.get().initial_position == positions[i],
        move |i| draft.change(|p| p.initial_position = positions[i]),
    );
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
            None,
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
        None,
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
    let cell = move |axis: usize| {
        entry(
            draft,
            None,
            move |p| p.grid[axis].to_string(),
            move |text| {
                let size = text
                    .parse::<i32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("Enter a positive grid size in pixels.")?;
                draft.change(|p| p.grid[axis] = size as u32);
                Ok(())
            },
        )
    };
    let grid = card().child(
        row()
            .flex_wrap()
            .gap(12_f32)
            .child(value_label(
                "Grid cell (px)",
                reset(draft, |p, d| p.grid != d.grid, |p, d| p.grid = d.grid),
            ))
            .child(dimensions(cell(0), cell(1)))
            .child(div().flex_1())
            .child(restart_badge()),
    );
    div().flex().flex_col().gap(14_f32).child(grid).child(
        card()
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
                    .child(value_label(
                        "New window",
                        reset(
                            draft,
                            |p, d| p.initial_size != d.initial_size,
                            |p, d| p.initial_size = d.initial_size,
                        ),
                    ))
                    .child(dimensions(size(0), size(1)))
                    .child(div().flex_1())
                    .child(sizes),
            )
            .child(
                div()
                    .text_size(13_f32)
                    .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                    .child("Width × height in grid cells, px, vw, vh or full."),
            )
            .child(
                row()
                    .gap(12_f32)
                    .flex_wrap()
                    .mt(10_f32)
                    .child(description(
                        "Placement",
                        "Where new and restored windows appear",
                    ))
                    .child(reset(
                        draft,
                        |p, d| p.initial_position != d.initial_position,
                        |p, d| p.initial_position = d.initial_position,
                    ))
                    .child(position),
            )
            .child(
                row()
                    .gap(12_f32)
                    .flex_wrap()
                    .mt(10_f32)
                    .child(value_label(
                        "Thumbnail FPS",
                        reset(
                            draft,
                            |p, d| p.thumbnail_fps != d.thumbnail_fps,
                            |p, d| p.thumbnail_fps = d.thumbnail_fps,
                        ),
                    ))
                    .child(rate)
                    .child(div().flex_1())
                    .child(fps),
            )
            .child(
                div()
                    .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                    .text_size(13_f32)
                    .child("Only windows outside the normal viewport are throttled."),
            ),
    )
}

fn keyboard(draft: Draft) -> Div {
    let repeat = card()
        .child(slider(
            draft,
            "Repeat delay",
            Scale::Delay,
            |p| p.keyboard.repeat_delay_ms.into(),
            |p, v| p.keyboard.repeat_delay_ms = v as i32,
        ))
        .child(slider(
            draft,
            "Repeat rate",
            Scale::Rate,
            |p| p.keyboard.repeat_rate.into(),
            |p, v| p.keyboard.repeat_rate = v as i32,
        ))
        .child(
            div()
                .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                .child("A rate of 0 turns off key repeat."),
        );
    let methods = [Ime::Fcitx5, Ime::Ibus, Ime::Inherit];
    let input = card()
        .child(
            row()
                .gap(12_f32)
                .flex_wrap()
                .child(description(
                    "Input method",
                    "Input environment for applications launched by Axial",
                ))
                .child(reset(draft, |p, d| p.ime != d.ime, |p, d| p.ime = d.ime))
                .child(restart_badge()),
        )
        .child(group(
            &["Fcitx5", "IBus", "Inherit"],
            move |i| draft.get().ime == methods[i],
            move |i| draft.change(|p| p.ime = methods[i]),
        ));
    div()
        .flex()
        .flex_col()
        .gap(14_f32)
        .child(repeat)
        .child(input)
        .child(caption("Keyboard layout"))
        .child(xkb::section(draft))
}

// Keep the destination on screen. Reverse the arrow only after reaching it.
#[derive(Clone, Copy)]
struct Preview {
    run: Signal<Instant>,
    position: Signal<f32>,
    right: Signal<bool>,
}

impl Preview {
    fn tick(self, start: Instant, from: f32, animation: AnimationConfig) {
        request_frame(move |now| {
            if !self.run.is_alive() || self.run.get_untracked() != start {
                return;
            }
            let right = self.right.get_untracked();
            let target = if right { 1. } else { 0. };
            if let Some(sample) = animation.sample(start, now) {
                self.position.set(from + (target - from) * sample);
                self.tick(start, from, animation);
            } else {
                self.position.set(target);
                self.right.set(!right);
            }
        });
    }
}

fn preview(draft: Draft, section: Page) -> Div {
    let sample = Preview {
        run: signal(Instant::now()),
        position: signal(if section == Page::Motion { 0. } else { 1. }),
        right: signal(section == Page::Motion),
    };
    let position = sample.position;
    let play = move || {
        let now = Instant::now();
        sample.run.set(now);
        sample.tick(now, position.get_untracked(), draft.get().animation);
    };
    let motion = memo(move || {
        let a = draft.get().animation;
        (a.easing, a.duration_ms)
    });
    let initial = std::cell::Cell::new(true);
    effect(move || {
        motion.get();
        if !initial.replace(false) {
            set_timeout(Duration::from_millis(160), play);
        }
    });
    if section == Page::Motion {
        let width = signal(0.);
        let track = row()
            .relative()
            .w_full()
            .h(78.)
            .dyn_style(|s| s.bg(color_scheme().surface_container_high))
            .rounded(16_f32)
            .overflow_clip()
            .justify_center()
            .on_resized(move |w, _| width.set_if_changed(w))
            .on_click(move |_| play())
            .cursor(CursorIcon::Pointer)
            .child(
                div()
                    .text_size(14_f32)
                    .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                    .child("Click to play"),
            )
            .child(
                row()
                    .absolute()
                    .top(15.)
                    .w(86.)
                    .h(48.)
                    .rounded(24_f32)
                    .justify_center()
                    .dyn_style(move |s| {
                        let c = color_scheme();
                        s.bg(c.primary)
                            .text_color(c.on_primary)
                            .left(12. + (width.get() - 110.) * position.get())
                    })
                    .child(dyn_view(move || {
                        sized_icon(
                            if sample.right.get() {
                                icons::ARROW_FORWARD
                            } else {
                                icons::ARROW_BACK
                            },
                            22.,
                        )
                    })),
            );
        return card().p(18_f32).child(track);
    }
    let scene = memo(move || {
        let p = draft.get();
        (
            p.unfocused_border_color,
            p.window_corner_radius,
            p.animation.mod_zoom,
            p.animation.grid_opacity,
            p.grid,
        )
    });
    let sample = div().w_full().child(dyn_view(move || {
        let (unfocused, radius, zoom, opacity, cell) = scene.get();
        // Preview the actual border color, including colors too faint for UI controls.
        let c = ColorScheme {
            primary: paint(draft.palette.get().unwrap_or_default().accent),
            ..color_scheme()
        };
        scene_view(c, unfocused, radius, zoom, opacity, cell, position)
    }));
    card()
        .p(14_f32)
        .gap(10_f32)
        .child(sample.cursor(CursorIcon::Pointer).on_click(move |_| play()))
}

fn scene_view(
    c: ColorScheme,
    unfocused: Option<[f64; 3]>,
    radius: u8,
    zoom: f64,
    opacity: f32,
    cell: [u32; 2],
    position: Signal<f32>,
) -> Div {
    use std::fmt::Write;
    let mut grid = String::new();
    // Bound line density at small zoom levels in the preview.
    let [dx, dy] = cell.map(|n| (f64::from(n) * zoom / 5.).max(4.));
    let nx = (300. / dx) as i32;
    let ny = (104. / dy) as i32;
    for i in -nx..=nx {
        write!(grid, "M{} 0v208", 300. + f64::from(i) * dx).expect("grid path");
    }
    for i in -ny..=ny {
        write!(grid, "M0 {}h600", 104. + f64::from(i) * dy).expect("grid path");
    }
    let frame = svg::rect(
        300. * (1. - zoom),
        104. * (1. - zoom),
        600. * zoom,
        208. * zoom,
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
            104. - 42. * zoom
        } else {
            104. - 68. * zoom
        };
        let window = svg::path(move || {
            let r = f64::from(radius).min(55. * zoom);
            let w = 160. * zoom - 2. * r;
            let h = 110. * zoom - 2. * r;
            format!(
                "M{} {y}h{w}q{r} 0 {r} {r}v{h}q0 {r} -{r} {r}h-{w}q-{r} 0 -{r} -{r}v-{h}q0 -{r} {r} -{r}Z",
                x() + r
            )
        })
        .fill(c.surface_container_high)
        .stroke(if active {
            c.primary
        } else {
            unfocused.map_or(Color::TRANSPARENT, paint)
        })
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
            .view_box(0., 0., 600., 208.)
            .w_full()
            .aspect_ratio(600. / 208.)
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
