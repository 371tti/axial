use super::*;
use axial_config::{InputDevice, PhysicalSeat, input_devices, validate_physical_seats};

pub(super) fn section(draft: Draft) -> Div {
    let seats = memo(move || draft.get().physical_seats.clone());
    let devices = signal(input_devices(&draft.get().physical_seats).map_err(|e| e.to_string()));
    let details = signal(false);
    let header = row()
        .pr(INSET)
        .gap(12_f32)
        .child(heading("Physical seats").flex_1())
        .child(reset(
            draft,
            |p, d| p.physical_seats != d.physical_seats,
            |p, d| p.physical_seats.clone_from(&d.physical_seats),
        ))
        .child(
            styled_button("Add seat", ButtonStyle::tonal().icon(icons::ADD))
                .w(ACTION_WIDTH)
                .on_click(move |_| {
                    draft.change(|p| {
                        let name = (1..)
                            .map(|n| format!("seat{n}"))
                            .find(|name| !p.physical_seats.iter().any(|s| &s.name == name))
                            .expect("finite seat list");
                        p.physical_seats.push(PhysicalSeat {
                            name,
                            devices: vec![],
                        });
                    });
                }),
        );
    let names = dyn_view(move || {
        let mut list = card();
        for (i, seat) in seats.get().into_iter().enumerate() {
            let field = bound_entry(
                draft.message,
                Some("Seat name"),
                move || seat.name.clone(),
                move |name| {
                    let mut next = seats.get();
                    next[i].name = name.into();
                    validate_physical_seats(&next)?;
                    draft.change(|p| p.physical_seats = next);
                    Ok(())
                },
            )
            .flex_1()
            .min_w(0.);
            let label = if i == 0 {
                description("Primary", "Receives input from unassigned devices")
            } else {
                div().flex_1().min_w(164.).child(format!("Seat {}", i + 1))
            };
            let actions = row()
                .w(FIELD_WIDTH + 12. + ACTION_WIDTH)
                .max_w(pct(100.))
                .gap(12_f32)
                .child(field)
                .child(
                    div()
                        .w(ACTION_WIDTH)
                        .flex_none()
                        .children((i != 0).then(|| {
                            text_button("Remove").w_full().on_click(move |_| {
                                draft.change(|p| {
                                    p.physical_seats.remove(i);
                                })
                            })
                        })),
                );
            list = list.child(wrap(16.).justify_end().child(label).child(actions));
        }
        list.child(caption(
            "Release all keys and buttons to apply changes. New seats need a spare seat or a restart.",
        ))
    });
    let actions = row()
        .gap(8_f32)
        .child(dyn_view(move || {
            text_button(if details.get() {
                "Hide details"
            } else {
                "Show all & paths"
            })
            .on_click(move |_| details.update(|v| *v = !*v))
        }))
        .child(
            styled_button("Refresh", ButtonStyle::text().trailing_icon(icons::REFRESH)).on_click(
                move |_| {
                    devices
                        .set(input_devices(&draft.get().physical_seats).map_err(|e| e.to_string()));
                },
            ),
        );
    let assignments = dyn_view(move || {
        let mut devices = match devices.get() {
            Ok(list) => list,
            Err(e) => return card().child(description("Cannot list input devices", e)),
        };
        let seats = seats.get();
        for path in seats.iter().flat_map(|s| &s.devices) {
            if !devices.iter().any(|d| d.paths.contains(path)) {
                devices.push(InputDevice {
                    paths: vec![path.clone()],
                    ..Default::default()
                });
            }
        }
        let mut list = card().child(description(
            "Select one or more seats per device",
            format!(
                "Click a seat’s mouse or press {} on a shared keyboard.",
                draft.get().shortcuts.next_seat
            ),
        ));
        let mut shown = 0;
        for device in devices {
            let assigned = targets(&seats, &device.paths);
            if !details.get()
                && !device.keyboard
                && !device.pointer
                && assigned == [0]
                && !device.name.is_empty()
            {
                continue;
            }
            list = list.child(device_row(draft, &seats, device, assigned, details.get()));
            shown += 1;
        }
        if shown == 0 {
            list = list.child(description(
                "No devices found",
                "Connect a keyboard or pointer and refresh.",
            ));
        }
        list
    });
    column(24.)
        .child(column(12.).child(header).child(names))
        .child(
            column(12.)
                .child(
                    wrap(16.)
                        .pr(INSET)
                        .justify_end()
                        .child(heading("Device assignments").flex_1().min_w(200.))
                        .child(actions),
                )
                .child(assignments),
        )
        .child(
            column(12.)
                .child(
                    wrap(16.)
                        .pr(INSET)
                        .justify_end()
                        .child(heading("Seat allocation").flex_1().min_w(176.))
                        .child(restart_badge()),
                )
                .child(card().child(spares(draft))),
        )
}

fn spares(draft: Draft) -> Div {
    let seats = [0, 1, 2, 4, 8, 16];
    let controls = row()
        .gap(12_f32)
        .max_w(pct(100.))
        .child(reset(
            draft,
            |p, d| p.preallocated_seats != d.preallocated_seats,
            |p, d| p.preallocated_seats = d.preallocated_seats,
        ))
        .child(group(
            seats.map(|n| (n, n.to_string())),
            move |count| draft.get().preallocated_seats == count,
            move |count| draft.change(|p| p.preallocated_seats = count),
        ))
        .child(entry(
            draft,
            None,
            |p| p.preallocated_seats.to_string(),
            move |s| {
                let n = s
                    .parse::<u8>()
                    .map_err(|_| "Enter a seat count from 0 to 255.")?;
                draft.change(|p| p.preallocated_seats = n.into());
                Ok(())
            },
        ));
    wrap(16.)
        .justify_end()
        .child(description(
            "Spare seats",
            "Reserved for new physical seats and interactive remote desktop or MCP sessions.",
        ))
        .child(controls)
}

fn targets(seats: &[PhysicalSeat], paths: &[String]) -> Vec<usize> {
    let mut selected: Vec<_> = seats
        .iter()
        .enumerate()
        .filter(|(_, s)| s.devices.iter().any(|p| paths.contains(p)))
        .map(|(i, _)| i)
        .collect();
    if selected.is_empty() {
        selected.push(0);
    }
    selected
}

fn toggle(seats: &mut [PhysicalSeat], paths: &[String], index: usize) {
    let mut selected = targets(seats, paths);
    if selected.contains(&index) {
        selected.retain(|&i| i != index);
    } else {
        selected.push(index);
    }
    for (i, seat) in seats.iter_mut().enumerate() {
        seat.devices.retain(|p| !paths.contains(p));
        if selected != [0] && selected.contains(&i) {
            seat.devices.extend_from_slice(paths);
        }
    }
}

fn device_row(
    draft: Draft,
    seats: &[PhysicalSeat],
    device: InputDevice,
    selected: Vec<usize>,
    details: bool,
) -> Div {
    let icon = if device.pointer && !device.paths.iter().any(|p| p.ends_with("-kbd")) {
        icons::MOUSE
    } else {
        icons::KEYBOARD
    };
    let name = if device.name.is_empty() {
        "Disconnected".to_owned()
    } else {
        device.name
    };
    let paths = signal(device.paths);
    let selected = signal(selected);
    let choices = group(
        seats.iter().map(|s| &s.name).enumerate(),
        move |i| selected.with(|s| s.contains(&i)),
        move |i| {
            paths.with(|paths| draft.change(|p| toggle(&mut p.physical_seats, paths, i)));
        },
    );
    let mut body = column(6.).child(
        wrap(16.)
            .justify_end()
            .child(
                row()
                    .flex_1()
                    .min_w(180.)
                    .gap(12_f32)
                    .child(sized_icon(icon, 20.))
                    .child(div().flex_1().min_w(0.).child(name)),
            )
            .child(choices),
    );
    if details || !device.pointer && !device.keyboard {
        for path in paths.get() {
            body = body.child(
                div()
                    .text_size(13_f32)
                    .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                    .child(path),
            );
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_composite_keyboard_can_be_shared_then_moved_and_returned() {
        let mut seats = [
            PhysicalSeat::default(),
            PhysicalSeat {
                name: "Guest".into(),
                devices: vec![],
            },
        ];
        let paths = ["kbd", "mouse"].map(|s| format!("/dev/input/by-path/test-event-{s}"));
        toggle(&mut seats, &paths, 1);
        assert_eq!(seats[0].devices, paths);
        assert_eq!(seats[1].devices, paths);
        validate_physical_seats(&seats).expect("shared input is valid");
        toggle(&mut seats, &paths, 0);
        assert_eq!(targets(&seats, &paths), [1]);
        toggle(&mut seats, &paths, 1);
        assert_eq!(targets(&seats, &paths), [0]);
        assert!(seats.iter().all(|s| s.devices.is_empty()));
    }
}
