use super::*;
use anti_webui_md3e::components::{TextFieldStyle, dialog, outlined_text_field};
use axial_config::ClientSync;
use std::num::NonZeroU32;

fn microseconds(text: &str) -> Result<NonZeroU32, String> {
    text.parse()
        .map_err(|_| "Enter a whole number of microseconds from 1 to 4,294,967,295.".into())
}

fn period(text: &str) -> Result<Option<NonZeroU32>, String> {
    (!text.is_empty()).then(|| microseconds(text)).transpose()
}

pub(super) fn section(draft: Draft) -> Div {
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
    column(16.)
        .child(callback_timing(draft))
        .child(
            field_row()
                .child(description(
                    "Frame margin (µs)",
                    "Fixed extra time for each estimate, before and after submission.",
                ))
                .child(reset(
                    draft,
                    |p, d| p.frame_margin_us != d.frame_margin_us,
                    |p, d| p.frame_margin_us = d.frame_margin_us,
                ))
                .child(margin),
        )
        .child(caption("Displays"))
        .child(displays(draft))
        .child(caption("Applications"))
        .child(applications(draft))
}

fn callback_timing(draft: Draft) -> Div {
    use axial_config::ClientScheduling::{Batch, Hybrid, Immediate, Spread};

    let mode = memo(move || draft.get().client_scheduling);
    card()
        .child(
            row()
                .child(div().flex_1().child("Frame callback timing"))
                .child(reset(
                    draft,
                    |p, d| p.client_scheduling != d.client_scheduling,
                    |p, d| p.client_scheduling = d.client_scheduling,
                )),
        )
        .child(group(
            [
                (Immediate, "Immediate"),
                (Spread, "Spread"),
                (Batch, "Batch"),
                (Hybrid, "Hybrid"),
            ],
            move |choice| mode.get() == choice,
            move |choice| draft.change(|p| p.client_scheduling = choice),
        ))
        .child(
            div()
                .text_size(14_f32)
                .dyn_style(|s| s.text_color(color_scheme().primary))
                .child("Spread, Batch and Hybrid are experimental and scheduled for removal."),
        )
        .child(dyn_view(move || {
            caption(match mode.get() {
                Immediate => "Send each callback as soon as it is eligible.",
                Spread => "Stagger callbacks so each priority level has its own time slot.",
                Batch => "Send all eligible callbacks at the same time.",
                Hybrid => "Give the highest priority a full time slot. Halve the slot for each lower priority.",
            })
        }))
}

fn displays(draft: Draft) -> Div {
    let displays = configured_displays(draft);
    div().child(dyn_view(move || {
        let names = displays.get();
        if names.is_empty() {
            return card().child(description(
                "Automatic display selection",
                "To set timing per display, choose Customize under GPU and startup. New displays apply after restart.",
            ));
        }
        let mut list = card().child(description(
            "Display sync",
            "Higher priorities reserve time first. Leave the period blank to follow the refresh rate. With sync off, updates run when time is available.",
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
            list = list.child(wrap(16.)
                .child(row().gap(10_f32).child(name).child(sync))
                .child(row().gap(8_f32).child("Period (µs)").child(interval))
                .child(row().gap(8_f32).child("Priority").child(priority)));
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

fn applications(draft: Draft) -> Div {
    let selected = signal(AppDialog::Closed);
    let rules = memo(move || draft.get().client_sync.clone());
    card()
        .child(wrap(12.)
            .child(description("App sync", "Apps follow display timing by default. Match a Wayland app ID or X11 class exactly."))
            .child(styled_button("Add app", ButtonStyle::tonal().icon(icons::ADD))
                .on_click(move |_| selected.set(AppDialog::New))))
        .child(dyn_view(move || {
            let mut list = column(12.);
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
            move || app_editor(draft, selected),
        ))
}

fn app_editor(draft: Draft, selected: Signal<AppDialog>) -> Div {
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
    column(16.)
        .w(480.)
        .p(24_f32)
        .child(div().text_size(22_f32).child("App timing"))
        .child(
            outlined_text_field(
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
                .child(settings_switch(sync.into())),
        )
        .child(
            outlined_text_field(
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
                    styled_button("Apply", ButtonStyle::filled()).on_click(move |_| finish(false)),
                ),
        )
}
