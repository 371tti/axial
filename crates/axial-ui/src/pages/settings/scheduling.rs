use super::*;
use anti_webui_md3e::components::{TextFieldStyle, dialog};
use axial_config::{ClientScheduling, ClientSync};
use std::num::NonZeroU32;

fn microseconds(text: &str) -> Result<NonZeroU32, String> {
    text.parse()
        .map_err(|_| "Enter a whole number of microseconds from 1 to 4,294,967,295.".into())
}

fn period(text: &str) -> Result<Option<NonZeroU32>, String> {
    (!text.is_empty()).then(|| microseconds(text)).transpose()
}

pub(super) fn section(live: Draft, height: Signal<f32>) -> Div {
    let scope = preview::inspect(live);
    column(0.).flex_1().min_h(0.).child(dyn_view(move || {
        let Some(result) = scope.get() else {
            return caption("Checking the running session…");
        };
        let current = live.get();
        let draft = live.stage();
        let active = match result {
            Ok(active) => active.map(|s| s.connectors),
            Err(e) => {
                return description(
                    "Scheduling preview unavailable",
                    format!("Restart Axial with preview support. {e}"),
                );
            }
        };
        let save = move || {
            if draft.save() {
                live.reload(true);
                if !live.failed.get_untracked() {
                    live.message.set("Saved to config.yaml".into());
                }
            }
        };
        let trial = preview::Preview::new(move |result| match result {
            Ok(true) => save(),
            Ok(false) => {
                draft.reset();
                draft.message.set("Previous settings restored".into());
            }
            Err(e) => {
                draft.failed.set(true);
                draft.message.set(e);
            }
        });
        let dirty = memo(move || draft.get() != current);
        effect(move || {
            if dirty.get() && !live.failed.get_untracked() {
                live.message.set(String::new());
            }
        });
        let online = active.is_some();
        let actions = wrap(12.)
            .flex_none()
            .px(INSET)
            .child(description(
                if online {
                    "Try changes for 15 seconds"
                } else {
                    "Editing another configuration"
                },
                if online {
                    "Apply starts a preview. Only Keep changes saves it."
                } else {
                    "This file is not used by the current session. Saving won't change it."
                },
            ))
            .child(
                row()
                    .gap(8_f32)
                    .child(text_button("Reset").on_click(move |_| draft.reset()))
                    .child(
                        styled_button(
                            if online { "Apply" } else { "Save file" },
                            ButtonStyle::filled()
                                .disabled_when(move || !dirty.get() || trial.busy.get()),
                        )
                        .on_click(move |_| {
                            if online {
                                draft.message.set("Applying…".into());
                                trial.apply(preview::Change::Scheduling(draft.get().scheduling()));
                            } else {
                                save();
                            }
                        }),
                    ),
            );
        column(12.)
            .flex_1()
            .min_h(0.)
            .child(actions.disabled(move || trial.busy.get()))
            .child(
                div()
                    .px(INSET)
                    .text_size(14_f32)
                    .dyn_style(move |s| {
                        s.text_color(if draft.failed.get() {
                            color_scheme().error
                        } else {
                            color_scheme().primary
                        })
                    })
                    .child(text(move || draft.message.get())),
            )
            .child(scroll(
                controls(draft, height, active).disabled(move || trial.busy.get()),
            ))
            .child(trial.dialog("Keep these timing settings?", height))
    }))
}

fn controls(draft: Draft, dialog_height: Signal<f32>, active: Option<Vec<String>>) -> Div {
    let margin = entry(
        draft,
        None,
        |p| p.frame_margin_us.to_string(),
        move |s| {
            let us = microseconds(s)?;
            draft.change(|p| p.frame_margin_us = us);
            Ok(())
        },
    );
    let timing = rows().child(callback_timing(draft)).child(
        field_row()
            .child(description(
                "Frame margin (µs)",
                "Extra time for app response, preparation and delivery.",
            ))
            .child(
                row()
                    .gap(12_f32)
                    .child(reset(
                        draft,
                        |p, d| p.frame_margin_us != d.frame_margin_us,
                        |p, d| p.frame_margin_us = d.frame_margin_us,
                    ))
                    .child(margin),
            ),
    );
    column(24.)
        .child(timing)
        .child(super::section("Displays", displays(draft, active)))
        .child(super::section(
            "Applications",
            applications(draft, dialog_height),
        ))
}

fn callback_timing(draft: Draft) -> Div {
    use ClientScheduling::{Batch, Hybrid, Immediate, Spread};

    let mode = memo(move || draft.get().client_scheduling);
    let choices = group(
        [
            (Immediate, "Immediate"),
            (Spread, "Spread"),
            (Batch, "Batch"),
            (Hybrid, "Hybrid"),
        ],
        move |choice| mode.get() == choice,
        move |choice| draft.change(|p| p.client_scheduling = choice),
    );
    card()
        .rounded(5_f32)
        .child(
            wrap(16.)
                .justify_end()
                .child(
                    row()
                        .gap(8_f32)
                        .flex_1()
                        .min_w(230.)
                        .child("Frame callback timing")
                        .child(reset(
                            draft,
                            |p, d| p.client_scheduling != d.client_scheduling,
                            |p, d| p.client_scheduling = d.client_scheduling,
                        )),
                )
                .child(choices),
        )
        .child(dyn_view(move || timeline(mode.get())))
        .child(
            row()
                .gap(8_f32)
                .text_size(14_f32)
                .dyn_style(|s| s.text_color(color_scheme().primary))
                .child(sized_icon(icons::INFO, 18.))
                .child(
                    div().flex_1().child(
                        "Spread, Batch and Hybrid are experimental and scheduled for removal.",
                    ),
                ),
        )
}

fn timeline(mode: ClientScheduling) -> Div {
    use ClientScheduling::{Batch, Hybrid, Immediate, Spread};

    // Percent of one example timeline. Each app needs 16 for its response
    // and 4 for margin. Only Immediate uses the individual eligibility times.
    let (hint, starts) = match mode {
        Immediate => (
            "Notify each app as soon as it becomes eligible, regardless of priority.",
            [15., 5., 25., 10.],
        ),
        Spread => (
            "Stagger callbacks so the highest priority app can finish closest to the deadline.",
            [80., 60., 40., 20.],
        ),
        Batch => (
            "Notify all apps together, leaving time for the slowest response.",
            [80.; 4],
        ),
        Hybrid => (
            "Keep a full gap for the highest priority, then halve the gap at each lower rank.",
            [80., 60., 50., 45.],
        ),
    };

    let c = color_scheme();
    let callback = || div().w(3.).h(18.).rounded(2_f32).bg(c.on_surface);
    let response = || div().h(12.).rounded(4_f32).bg(c.primary);
    let margin = || div().h(6.).rounded(3_f32).bg(c.tertiary);
    let legend = wrap(16.)
        .child(row().gap(6_f32).child(callback()).child("Callback"))
        .child(
            row()
                .gap(6_f32)
                .child(response().w(20.))
                .child("Estimated response"),
        )
        .child(row().gap(6_f32).child(margin().w(14.)).child("Margin"));
    let axis = row()
        .gap(4_f32)
        .child(div().w(76.).child("Priority"))
        .child("Earlier")
        .child(sized_icon(icons::ARROW_FORWARD, 16.))
        .child("Later")
        .child(div().flex_1())
        .child("Image selection");
    let mut lanes = column(10.).relative();
    for (priority, start) in ["4 · High", "3", "2", "1 · Low"].into_iter().zip(starts) {
        let bar = row()
            .absolute()
            .left(pct(start))
            .top(0.)
            .w(pct(20.))
            .h(20.)
            .child(response().w(pct(80.)))
            .child(margin().w(pct(20.)))
            .child(callback().absolute().left(0.).top(1.));
        let track = row()
            .relative()
            .flex_1()
            .h(20.)
            .child(div().w_full().h(2.).bg(c.outline_variant))
            .child(bar);
        lanes = lanes.child(row().child(div().w(80.).child(priority)).child(track));
    }
    let deadline = div()
        .absolute()
        .right(0.)
        .top(0.)
        .bottom(0.)
        .w(2.)
        .bg(c.on_surface_variant);
    column(12.).child(caption(hint)).child(
        column(16.)
            .p(20_f32)
            .rounded(16_f32)
            .bg(c.surface_container_high)
            .text_size(13_f32)
            .text_color(c.on_surface_variant)
            .child(axis)
            .child(lanes.child(deadline))
            .child(
                wrap(12.)
                    .child(legend)
                    .child(div().flex_1())
                    .child("Example · 4 apps"),
            ),
    )
}

fn displays(draft: Draft, active: Option<Vec<String>>) -> Div {
    let displays = graphics::configured_displays(draft);
    div().child(dyn_view(move || {
        let names = displays.get();
        if names.is_empty() {
            return card().child(description(
                "Automatic display selection",
                "To set timing per display, choose Customize under GPU and startup.",
            )).child(row().child(restart_badge()));
        }
        // The controls wrap as one unit. Names never determine the column widths.
        let display_row = |name: Div, sync: Div, period: Div, priority: Div| {
            let controls = row()
                .w(300.)
                .max_w(pct(100.))
                .gap(12_f32)
                .child(row().flex_none().w(52.).justify_center().child(sync))
                .child(period.flex_1().min_w(0.))
                .child(priority.flex_1().min_w(0.));
            wrap(8.)
                .justify_end()
                .child(name.flex_1().min_w(108.))
                .child(controls)
        };
        let mut list = card()
            .child(caption("Higher priorities reserve time first. A blank period follows the refresh rate. With sync off, updates use spare time."))
            .child(display_row(
                caption("Display"),
                caption("Sync"),
                caption("Period (µs)").pl(16_f32),
                caption("Priority").pl(16_f32),
            ));
        for (index, name) in names.into_iter().enumerate() {
            let sync = settings_switch(Binding::new(
                move || draft.get().outputs.get(index).is_some_and(|o| o.sync),
                move |on| draft.change(|p| p.outputs[index].sync = on),
            ));
            let interval = entry(
                draft,
                Some("Auto"),
                move |p| {
                    p.outputs.get(index)
                        .and_then(|o| o.sync_period_us)
                        .map(|us| us.to_string())
                        .unwrap_or_default()
                },
                move |s| {
                    let us = period(s)?;
                    draft.change(|p| p.outputs[index].sync_period_us = us);
                    Ok(())
                },
            );
            let priority = entry(
                draft,
                None,
                move |p| {
                    p.outputs.get(index)
                        .map(|o| o.sync_priority.to_string())
                        .unwrap_or_default()
                },
                move |s| {
                    let n = s.parse()
                        .map_err(|_| "Enter a whole number from -2,147,483,648 to 2,147,483,647.")?;
                    draft.change(|p| p.outputs[index].sync_priority = n);
                    Ok(())
                },
            );
            let mut row = display_row(div().child(name.clone()), sync, interval, priority);
            if active.as_ref().is_some_and(|names| !names.contains(&name)) {
                row = column(8.).child(row).child(
                    wrap(8.).child(restart_badge()).child(caption("Excluded from the preview. Start Axial with this connector in config.yaml."))
                );
            }
            list = list.child(row);
        }
        list
    }))
}

#[derive(Clone)]
enum AppDialog {
    Closed,
    New,
    Edit(String),
}

fn applications(draft: Draft, dialog_height: Signal<f32>) -> Div {
    let selected = signal(AppDialog::Closed);
    let rules = memo(move || draft.get().client_sync.clone());
    card()
        .child(wrap(12.)
            .child(description("App sync", "Apps follow display timing by default. Match a Wayland app ID or X11 class exactly."))
            .child(styled_button("Add app", ButtonStyle::tonal().icon(icons::ADD))
                .on_click(move |_| selected.set(AppDialog::New))))
        .child(dyn_view(move || {
            let mut list = column(20.);
            for (name, rule) in rules.get() {
                let timing = match (rule.sync, rule.sync_period_us) {
                    (false, _) => "Sync off".into(),
                    (true, None) => "Display timing".into(),
                    (true, Some(us)) => format!("Sync on · At least {us} µs between callbacks"),
                };
                list = list.child(row()
                    .child(description(name.clone(), timing))
                    .child(text_button("Edit").on_click(move |_| selected.set(AppDialog::Edit(name.clone())))));
            }
            list
        }))
        .child(dialog(
            move || !matches!(selected.get(), AppDialog::Closed),
            move || selected.set(AppDialog::Closed),
            move || app_editor(dialog_body(dialog_height), draft, selected),
        ))
}

fn app_editor(body: Div, draft: Draft, selected: Signal<AppDialog>) -> Div {
    let original = draft.values.get_untracked().expect("loaded settings");
    let (previous, rule) = match selected.get_untracked() {
        AppDialog::New => (None, ClientSync::default()),
        AppDialog::Edit(name) => (Some(name.clone()), original.client_sync[&name]),
        AppDialog::Closed => unreachable!("open app dialog"),
    };
    let id = signal(previous.clone().unwrap_or_default());
    let sync = signal(rule.sync);
    let interval = signal(
        rule.sync_period_us
            .map(|us| us.to_string())
            .unwrap_or_default(),
    );
    let error = signal(String::new());
    let mut actions = row().gap(8_f32);
    let editing = previous.is_some();
    let finish = Rc::new(move |remove: bool| {
        if draft.get().client_sync != original.client_sync {
            error.set("App settings changed. Cancel and reopen this entry.".into());
            return;
        }
        let change = if remove {
            None
        } else {
            let app = id.get();
            if app.trim().is_empty() {
                error.set("Enter a Wayland app ID or X11 class.".into());
                return;
            }
            if previous.as_ref() != Some(&app) && original.client_sync.contains_key(&app) {
                error.set("This app is already listed. Edit its row instead.".into());
                return;
            }
            let sync_period_us = match period(interval.get().trim()) {
                Ok(value) => value,
                Err(e) => return error.set(e),
            };
            Some((
                app,
                ClientSync {
                    sync: sync.get(),
                    sync_period_us,
                },
            ))
        };
        draft.change(|p| {
            if let Some(old) = &previous {
                p.client_sync.remove(old);
            }
            if let Some((app, rule)) = change {
                p.client_sync.insert(app, rule);
            }
        });
        selected.set(AppDialog::Closed);
    });
    if editing {
        let finish = finish.clone();
        actions = actions.child(
            text_button("Remove")
                .dyn_style(|s| s.text_color(color_scheme().error))
                .on_click(move |_| finish(true)),
        );
    }
    body.child(div().text_size(22_f32).child("App timing"))
        .child(
            text_field(
                id,
                TextFieldStyle::new().label("Wayland app ID or X11 class"),
            )
            .w_full(),
        )
        .child(
            row()
                .child(description(
                    "Sync with displays",
                    "With sync off, callback requests alone do not trigger updates.",
                ))
                .child(settings_switch(sync)),
        )
        .child(
            text_field(
                interval,
                TextFieldStyle::new()
                    .label("Minimum period (µs)")
                    .placeholder("Auto"),
            )
            .w_full(),
        )
        .child(caption(
            "Only used with sync on. Leave blank for display timing.",
        ))
        .child(
            div()
                .text_size(13_f32)
                .dyn_style(|s| s.text_color(color_scheme().error))
                .child(text(move || error.get())),
        )
        .child(
            actions
                .child(div().flex_1())
                .child(text_button("Cancel").on_click(move |_| selected.set(AppDialog::Closed)))
                .child(
                    styled_button("Done", ButtonStyle::filled()).on_click(move |_| finish(false)),
                ),
        )
}
