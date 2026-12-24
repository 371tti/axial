use super::*;
use axial_core::{PhysicalSeat, input_devices, validate_physical_seats};

pub(super) fn section(draft: Draft) -> Div {
    let seats = memo(move || draft.get().physical_seats.clone());
    let devices = signal(input_devices().map_err(|e| e.to_string()));
    let header = row()
        .gap(12_f32)
        .flex_wrap()
        .child(restart_badge())
        .child(div().flex_1())
        .child(reset(
            draft,
            |p, d| p.physical_seats != d.physical_seats,
            |p, d| p.physical_seats.clone_from(&d.physical_seats),
        ))
        .child(
            styled_button("Add seat", ButtonStyle::tonal()).on_click(move |_| {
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
        let mut list = div().flex().flex_col().gap(16_f32);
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
            .w(200.);
            let mut item = row().gap(12_f32).flex_wrap();
            if i == 0 {
                item = item
                    .child(description(
                        "Primary seat",
                        "Receives all unassigned devices.",
                    ))
                    .child(field);
            } else {
                item = item
                    .child(description(
                        "Additional seat",
                        "Remove to return devices to primary.",
                    ))
                    .child(field)
                    .child(text_button("Remove").on_click(move |_| {
                        draft.change(|p| {
                            p.physical_seats.remove(i);
                        });
                    }));
            }
            list = list.child(item);
        }
        list
    });
    let refresh = text_button("Refresh").on_click(move |_| {
        devices.set(input_devices().map_err(|e| e.to_string()));
    });
    div()
        .flex()
        .flex_col()
        .gap(14_f32)
        .child(
            card()
                .child(header)
                .child(names)
                .child(caption("Use 1–32 letters (A–Z, a–z), digits, - or _.")),
        )
        .child(
            row()
                .child(caption("Device assignments"))
                .child(div().flex_1())
                .child(refresh),
        )
        .child(dyn_view(move || {
            let mut devices = match devices.get() {
                Ok(list) => list,
                Err(e) => return card().child(description("Cannot list input devices", e)),
            };
            let seats = seats.get();
            let labels: Vec<_> = seats.iter().map(|s| &s.name).collect();
            for path in seats.iter().flat_map(|s| &s.devices) {
                devices
                    .entry(path.clone())
                    .or_insert_with(|| "Disconnected".into());
            }
            if devices.is_empty() {
                return card().child(description(
                    "No devices found",
                    "Connect a keyboard or pointer and refresh.",
                ));
            }
            let mut list = card();
            for (path, name) in devices {
                let selected = seats
                    .iter()
                    .position(|s| s.devices.contains(&path))
                    .unwrap_or(0);
                let detail = path.strip_prefix("/dev/input/").unwrap_or(&path);
                let label = description(name, detail);
                let path = signal(path);
                let choices = group(
                    &labels,
                    move |i| i == selected,
                    move |i| {
                        let path = path.get_untracked();
                        draft.change(|p| {
                            let seats = &mut p.physical_seats;
                            seats[selected].devices.retain(|d| d != &path);
                            if i != 0 {
                                seats[i].devices.push(path);
                            }
                        });
                    },
                );
                list = list.child(row().gap(12_f32).flex_wrap().child(label).child(choices));
            }
            list
        }))
}
