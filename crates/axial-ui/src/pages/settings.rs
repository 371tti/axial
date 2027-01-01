use super::*;
use anti_webui::core::tree::with_doc;
use axial_config::AnimationConfig;
use std::time::{Duration, Instant};

use super::live::Draft;
// Use the same fields for the dirty indicator and for restoring defaults.
// Some controls (e.g. the terminal command and its shortcut) edit a pair.
macro_rules! reset_fields {
    ($draft:expr, $($($field:ident).+),+) => {
        reset(
            $draft,
            |p, d| $(p.$($field).+ != d.$($field).+)||+,
            |p, d| { $(p.$($field).+.clone_from(&d.$($field).+);)+ },
        )
    };
}

mod colors;
mod fields;
pub(super) mod global;
mod graphics;
mod input;
mod layout;
mod preview;
mod programs;
mod remote;
mod scheduling;
mod seats;
mod xkb;
use anti_webui_md3e::components::switch as settings_switch;
use colors::colors;
use input::{bound_entry, entry, field_editor, text_field};

const INSET: f32 = 20.;
const FIELD_WIDTH: f32 = 224.;
const ACTION_WIDTH: f32 = 124.;

pub(super) fn editor(
    prefs: Draft,
    section: Page,
    page: Signal<Page>,
    dialog_height: Signal<f32>,
) -> Div {
    let controls = match section {
        Page::Appearance => colors(prefs),
        Page::Motion => easing(prefs),
        Page::Viewport => viewport(prefs),
        Page::Keyboard => keyboard(prefs, dialog_height),
        Page::Seats => seats::section(prefs),
        Page::Programs | Page::Session => programs::section(prefs, section, dialog_height),
        Page::Remote => remote::section(prefs),
        Page::Graphics => graphics::section(page),
        Page::Layout => layout::section(dialog_height),
        Page::Startup => graphics::startup(prefs),
        Page::Scheduling => return scheduling::section(prefs, dialog_height),
        Page::Shortcuts | Page::Shaders => fields::section(prefs, section, dialog_height),
        Page::Info => {
            unreachable!("the Info page is rendered before constructing the settings editor")
        }
    };
    scroll(controls)
}

fn scroll(controls: Div) -> Div {
    div()
        .flex_1()
        .min_h(0.)
        .mr(-16_f32)
        .pr(16_f32)
        .overflow_y_scroll()
        .child(controls.w_full().pb(12_f32))
}

fn dialog_body(height: Signal<f32>) -> Div {
    column(20.)
        .w(528.)
        .max_w(pct(100.))
        .dyn_style(move |s| s.max_h(height.get()))
        .overflow_y_scroll()
        .p(24_f32)
}

fn editor_actions(
    draft: Draft,
    error: Signal<String>,
    submit: Div,
    can_remove: bool,
    close: impl Fn() + Copy + 'static,
    edit: impl Fn(&mut Preferences, bool) -> Result<(), String> + 'static,
) -> [Div; 2] {
    let finish = Rc::new(move |remove| match draft.try_change(|p| edit(p, remove)) {
        Ok(()) => close(),
        Err(e) => error.set(e),
    });
    let mut actions = row().gap(8_f32);
    if can_remove {
        let finish = finish.clone();
        actions = actions.child(
            text_button("Remove")
                .dyn_style(|s| s.text_color(color_scheme().error))
                .on_click(move |_| finish(true)),
        );
    }
    [
        div()
            .text_size(13_f32)
            .dyn_style(|s| s.text_color(color_scheme().error))
            .child(text(move || error.get())),
        actions
            .child(div().flex_1())
            .child(text_button("Cancel").on_click(move |_| close()))
            .child(submit.on_click(move |_| finish(false))),
    ]
}

fn heading(title: &'static str) -> Div {
    div()
        .flex_none()
        .pl(INSET)
        .text_size(16_f32)
        .dyn_style(|s| s.text_color(color_scheme().primary))
        .child(title)
}

fn section(title: &'static str, content: Div) -> Div {
    column(12.).child(heading(title)).child(content)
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

fn startup_section(title: &'static str, content: Div) -> Div {
    column(12.)
        .child(
            wrap(12.)
                .pr(INSET)
                .child(heading(title).flex_1().min_w(176.))
                .child(restart_badge()),
        )
        .child(content)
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
    column(6.).flex_1().min_w(164.).child(label.into()).child(
        div()
            .text_size(14_f32)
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
    div().flex_none().size(32.).child(dyn_view(move || {
        if dirty.get() {
            row()
                .size(32.)
                .justify_center()
                .rounded(16_f32)
                .focusable()
                .cursor(CursorIcon::Pointer)
                .sheet(|| {
                    Rc::new(
                        Sheet::default()
                            .hover(|s| s.bg(color_scheme().on_surface.with_alpha(0.12))),
                    )
                })
                .child(sized_icon(icons::RESTART_ALT, 18.))
                .on_click(move |e| {
                    e.stop_propagation();
                    draft.change(|p| restore(p, &draft.defaults.get_untracked()));
                })
        } else {
            div().hidden()
        }
    }))
}

fn column(gap: f32) -> Div {
    div().flex().flex_col().gap(gap)
}

fn wrap(gap: f32) -> Div {
    row().flex_wrap().gap(gap)
}

// Shared outer corners join consecutive settings without clipping their contents to each row.
fn rows() -> Div {
    column(3.).flex_none().rounded(18_f32).overflow_clip()
}

fn card() -> Div {
    column(20.)
        .flex_none()
        .dyn_style(|s| s.bg(color_scheme().surface_container))
        .p(INSET)
        .rounded(18_f32)
}

fn field_row() -> Div {
    wrap(16.)
        .flex_none()
        .min_h(68.)
        .justify_end()
        .dyn_style(|s| s.bg(color_scheme().surface_container))
        .rounded(5_f32)
        .px(INSET)
        .py(18_f32)
}

fn dimensions(width: Div, height: Div) -> Div {
    row().gap(12_f32).child(width).child("×").child(height)
}

fn group<T: Copy + 'static>(
    choices: impl IntoIterator<Item = (T, impl Into<String>)>,
    selected: impl Fn(T) -> bool + Copy + 'static,
    choose: impl Fn(T) + Copy + 'static,
) -> Div {
    let mut buttons = wrap(3.).justify_end();
    for (value, label) in choices {
        let active = memo(move || selected(value));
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
                            s.bg(c.surface_container_highest)
                                .text_color(c.on_surface)
                                .rounded(8_f32)
                        }
                    })
                    .hover(|s| {
                        if active.get() {
                            s.bg(c.primary.mix(c.on_primary, 0.08))
                        } else {
                            s.bg(c.surface_container_highest.mix(c.on_surface, 0.08))
                        }
                    })
                    .focus_visible(|s| s.outline(2_f32).outline_color(c.primary)),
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
            .child(label.into())
            .on_click(move |_| choose(value));
        buttons = buttons.child(item);
    }
    buttons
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

fn value_label(label: impl Into<String>, restore: Div) -> Div {
    row()
        .flex_none()
        .w(192.)
        .child(div().flex_1().child(label.into()))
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
        move |p, text| {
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
            write(p, n);
            Ok(())
        },
    );
    let restore = reset(
        draft,
        move |p, d| read(p) != read(d),
        move |p, d| write(p, read(d)),
    );
    let name = if curve {
        value_label(label, restore).w(64.)
    } else {
        value_label(format!("{label} ({unit})"), restore)
    };
    let controls = row()
        .flex_1()
        .min_w(if curve { 208. } else { 244. })
        .gap(16_f32)
        .child(styled_slider(value, SliderStyle::new().range(range).track(8.)).flex_1())
        .child(field);
    wrap(16.).child(name).child(controls)
}

fn easing(draft: Draft) -> Div {
    let presets = group(
        [
            (draft.defaults.get_untracked().animation.easing, "Default"),
            ([0., 0., 1., 1.], "Linear"),
            ([0.42, 0., 1., 1.], "Ease in"),
            ([0., 0., 0.58, 1.], "Ease out"),
            ([0.42, 0., 0.58, 1.], "Ease in-out"),
            ([0.34, 1.56, 0.64, 1.], "Overshoot"),
        ],
        move |curve| draft.get().animation.easing == curve,
        move |curve| draft.change(|p| p.animation.easing = curve),
    );
    let mut sliders = column(16.).flex_1().min_w(296.);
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
    let reset = reset_fields!(draft, animation.easing);
    let duration = slider(
        draft,
        "Duration",
        Scale::Duration,
        |p| p.animation.duration_ms.into(),
        |p, v| p.animation.duration_ms = v as u16,
    );
    column(24.)
        .child(section(
            "Window animations",
            rows()
                .child(preview(draft, Page::Motion))
                .child(card().rounded(5_f32).child(duration)),
        ))
        .child(section(
            "Easing",
            rows()
                .child(
                    field_row()
                        .child(row().flex_1().min_w(104.).child("Preset").child(reset))
                        .child(presets),
                )
                .child(
                    card()
                        .rounded(5_f32)
                        .child(wrap(32.).justify_center().child(curve).child(sliders)),
                ),
        ))
}

fn toggle(
    draft: Draft,
    label: &'static str,
    hint: &'static str,
    read: impl Fn(&Preferences) -> bool + Copy + 'static,
    write: impl Fn(&mut Preferences, bool) + Copy + 'static,
) -> Div {
    row()
        .gap(16_f32)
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
    use axial_config::InitialPosition::{Avoid, Cascade, Center};
    let position = group(
        [
            (Center, "Center"),
            (Cascade, "Cascade"),
            (Avoid, "Avoid overlap"),
        ],
        move |v| draft.get().initial_position == v,
        move |v| draft.change(|p| p.initial_position = v),
    );
    let sizes = group(
        [
            ([Length::Vw(50), Length::Vh(100)], "Half"),
            ([Length::Vw(75), Length::Vh(100)], "Wide"),
            ([Length::Full; 2], "Full"),
        ],
        move |v| draft.get().initial_size == v,
        move |v| draft.change(|p| p.initial_size = v),
    );
    let fps = group(
        [
            (None, "Normal"),
            (Some(0), "Pause"),
            (Some(15), "15"),
            (Some(30), "30"),
            (Some(60), "60"),
        ],
        move |v| draft.get().thumbnail_fps == v,
        move |v| draft.change(|p| p.thumbnail_fps = v),
    );
    let size = move |axis: usize| {
        entry(
            draft,
            None,
            move |p| p.initial_size[axis].to_string(),
            move |p, text| {
                p.initial_size[axis] = Length::parse(text)?;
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
        move |p, text| {
            let n = if text.eq_ignore_ascii_case("normal") {
                None
            } else {
                Some(
                    text.parse()
                        .map_err(|_| "Use Normal or a frame rate of 0–255.")?,
                )
            };
            p.thumbnail_fps = n;
            Ok(())
        },
    );
    let cell = move |axis: usize| {
        entry(
            draft,
            None,
            move |p| p.grid[axis].to_string(),
            move |p, text| {
                let size = text
                    .parse::<i32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("Enter a positive grid size in pixels.")?;
                p.grid[axis] = size as u32;
                Ok(())
            },
        )
    };
    let grid = rows()
        .child(preview(draft, Page::Viewport))
        .child(
            field_row()
                .child(
                    column(8.)
                        .flex_1()
                        .min_w(222.)
                        .items_start()
                        .child("Grid cell (px)")
                        .child(restart_badge()),
                )
                .child(reset_fields!(draft, grid))
                .child(dimensions(cell(0), cell(1))),
        )
        .child(card().rounded(5_f32).child(slider(
            draft,
            "Mod zoom",
            Scale::Percent(5.),
            |p| p.animation.mod_zoom * 100.,
            |p, v| p.animation.mod_zoom = v / 100.,
        )))
        .child(card().rounded(5_f32).child(slider(
            draft,
            "Grid opacity",
            Scale::Percent(0.),
            |p| f64::from(p.animation.grid_opacity) * 100.,
            |p, v| p.animation.grid_opacity = (v / 100.) as f32,
        )));
    let windows = rows()
        .child(
            card()
                .rounded(5_f32)
                .child(
                    wrap(16.)
                        .justify_end()
                        .child(description(
                            "New window size",
                            "Width × height in grid cells, px, vw, vh or full.",
                        ))
                        .child(
                            row()
                                .gap(12_f32)
                                .child(reset_fields!(draft, initial_size))
                                .child(dimensions(size(0), size(1))),
                        ),
                )
                .child(sizes),
        )
        .child(
            field_row()
                .child(description(
                    "Placement",
                    "Where new and restored windows appear.",
                ))
                .child(
                    wrap(12.)
                        .child(reset_fields!(draft, initial_position))
                        .child(position),
                ),
        );
    let thumbnails = card()
        .child(
            wrap(16.)
                .justify_end()
                .child(description(
                    "Thumbnail FPS",
                    "Limit updates outside the normal viewport.",
                ))
                .child(
                    row()
                        .gap(12_f32)
                        .child(reset_fields!(draft, thumbnail_fps))
                        .child(rate),
                ),
        )
        .child(fps);
    column(24.)
        .child(section("Grid and zoom", grid))
        .child(section("New windows", windows))
        .child(section("Thumbnails", thumbnails))
}

fn keyboard(draft: Draft, dialog_height: Signal<f32>) -> Div {
    let repeat = rows()
        .child(card().rounded(5_f32).child(slider(
            draft,
            "Repeat delay",
            Scale::Delay,
            |p| p.keyboard.repeat_delay_ms.into(),
            |p, v| p.keyboard.repeat_delay_ms = v as i32,
        )))
        .child(
            card()
                .rounded(5_f32)
                .gap(8_f32)
                .child(slider(
                    draft,
                    "Repeat rate",
                    Scale::Rate,
                    |p| p.keyboard.repeat_rate.into(),
                    |p, v| p.keyboard.repeat_rate = v as i32,
                ))
                .child(caption("Set the rate to 0 to turn off key repeat.")),
        );
    let fcitx = if programs::installed("fcitx5") {
        "Fcitx5"
    } else {
        "Fcitx5 (not found)"
    };
    let using_fcitx = memo(move || draft.get().ime == Ime::Fcitx5);
    let input = card().child(
        wrap(16.)
            .justify_end()
            .child(description(
                "Input method",
                "For applications launched by Axial.",
            ))
            .child(
                wrap(12.)
                    .child(reset_fields!(draft, ime))
                    .child(group(
                        [
                            (Ime::Fcitx5, fcitx),
                            (Ime::Ibus, "IBus"),
                            (Ime::Inherit, "Inherit"),
                        ],
                        move |ime| draft.get().ime == ime,
                        move |ime| draft.change(|p| p.ime = ime),
                    )),
            ),
    ).child(dyn_view(move || {
        if !using_fcitx.get() {
            return div().hidden();
        }
        column(8.)
            .child(
                row()
                    .gap(8_f32)
                    .dyn_style(|s| s.text_color(color_scheme().primary))
                    .child(sized_icon(icons::INFO, 18.))
                    .child("Separate input modes by seat"),
            )
            .child(caption(
                "In Fcitx5 → Global Options → Behavior, set Share Input State to No \
                 (ShareInputState=No). Axial leaves this setting unchanged.",
            ))
            .child(caption(
                "Use Wayland text input for local, remote desktop and MCP seats. Apps that \
                 connect directly to Fcitx5 over D-Bus can still share a mode in the same field.",
            ))
            .child(caption(
                "If the IME only works locally in a Qt app, try Applications → Single-seat compatibility.",
            ))
    }));
    column(24.)
        .child(section(
            "Keyboard layout",
            xkb::section(draft, dialog_height),
        ))
        .child(section("Key repeat", repeat))
        .child(startup_section("Text input", input))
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
        return card().rounded(5_f32).child(track);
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
        .rounded(5_f32)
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
        write!(grid, "M{} 0v208", 300. + f64::from(i) * dx)
            .expect("writing a vertical grid line to an SVG path string cannot fail");
    }
    for i in -ny..=ny {
        write!(grid, "M0 {}h600", 104. + f64::from(i) * dy)
            .expect("writing a horizontal grid line to an SVG path string cannot fail");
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
