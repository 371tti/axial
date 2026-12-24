//! Physical display coordinates use the top left as origin. World cameras are independent.
use super::*;
mod protocol;
use protocol::Snapshot;

#[derive(Clone, Debug, PartialEq)]
struct Display {
    name: String,
    position: [i64; 2],
    native: [i32; 2],
    rotation: u32,
}

impl Display {
    fn size(&self) -> [i64; 2] {
        let [w, h] = self.native.map(i64::from);
        if self.rotation.is_multiple_of(2) {
            [w, h]
        } else {
            [h, w]
        }
    }

    fn end(&self, axis: usize) -> i64 {
        self.position[axis] + self.size()[axis]
    }

    // A positive span is overlap, zero is contact, a negative span is a gap.
    fn spans(&self, other: &Self) -> [i64; 2] {
        [0, 1].map(|i| self.end(i).min(other.end(i)) - self.position[i].max(other.position[i]))
    }
}

// Project onto the nearest free edge. Align ends and centers within 10 preview pixels.
fn snap(displays: &[Display], index: usize, desired: [i64; 2], margin: i64) -> [i64; 2] {
    let mut moving = displays[index].clone();
    let size = moving.size();
    let mut best = (u64::MAX, desired);
    for (i, anchor) in displays.iter().enumerate() {
        if i == index {
            continue;
        }
        for axis in 0..2 {
            let cross = 1 - axis;
            let start = anchor.position[cross];
            let end = anchor.end(cross) - size[cross];
            let align = [start, end, (start + end) / 2]
                .into_iter()
                .min_by_key(|n| n.abs_diff(desired[cross]))
                .expect("three alignments");
            let offset = if (align - desired[cross]).abs() <= margin {
                align
            } else {
                desired[cross].clamp(start - size[cross] + 1, anchor.end(cross) - 1)
            };
            for edge in [anchor.position[axis] - size[axis], anchor.end(axis)] {
                moving.position[axis] = edge;
                moving.position[cross] = offset;
                let cost = desired[axis].abs_diff(edge) + desired[cross].abs_diff(offset);
                if cost < best.0
                    && !displays
                        .iter()
                        .enumerate()
                        .any(|(j, d)| j != index && moving.spans(d).into_iter().all(|s| s > 0))
                {
                    best = (cost, moving.position);
                }
            }
        }
    }
    best.1
}

fn problem(displays: &[Display]) -> Option<&'static str> {
    for (i, d) in displays.iter().enumerate() {
        if (0..2).any(|a| i32::try_from(d.position[a]).is_err() || d.end(a) > i64::from(i32::MAX)) {
            return Some("Display position is out of range.");
        }
        if displays[..i]
            .iter()
            .any(|other| d.spans(other).into_iter().all(|s| s > 0))
        {
            return Some("Displays overlap. Move them apart.");
        }
    }
    // The pointer can cross only a shared edge, never a gap or a corner.
    let mut reached = vec![false; displays.len()];
    let mut visit = vec![0];
    reached[0] = true;
    while let Some(i) = visit.pop() {
        for (j, d) in displays.iter().enumerate() {
            let [w, h] = d.spans(&displays[i]);
            if !reached[j] && ((w == 0 && h > 0) || (h == 0 && w > 0)) {
                reached[j] = true;
                visit.push(j);
            }
        }
    }
    reached
        .contains(&false)
        .then_some("Join all displays along an edge so the pointer can cross.")
}

type Screens = Signal<Vec<Display>>;

pub(super) fn section() -> Div {
    let saved = signal(None::<Snapshot>);
    let selected = signal(0usize);
    let busy = signal(false);
    let status = signal(Ok::<_, String>(""));
    let reply = ui_channel(
        move |(applying, result): (bool, Result<Snapshot, String>)| {
            busy.set(false);
            match result {
                Ok(snapshot) => {
                    if !applying || selected.get_untracked() >= snapshot.displays.len() {
                        selected.set(0);
                    }
                    saved.set(Some(snapshot));
                    status.set(Ok(if applying {
                        "Layout applied"
                    } else {
                        "Display layout"
                    }));
                }
                Err(error) => status.set(Err(error)),
            }
        },
    );
    let request = move |change: Option<(Snapshot, Vec<Display>)>| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        let applying = change.is_some();
        status.set(Ok(if applying {
            "Applying…"
        } else {
            "Reading displays…"
        }));
        let reply = reply.clone();
        std::thread::spawn(move || {
            let result = wayland_client::Connection::connect_to_env()
                .map_err(|e| e.to_string())
                .and_then(|conn| protocol::request(conn, change).map_err(|e| e.to_string()));
            reply.send((applying, result));
        });
    };
    request(None);
    let refresh = request.clone();
    div()
        .flex()
        .flex_col()
        .gap(12_f32)
        .child(
            row()
                .gap(10_f32)
                .child(div().flex_1().child(dyn_view(move || match status.get() {
                    Ok(title) => description(
                        title,
                        "Drag to a shared edge. Apply saves the layout without moving World cameras.",
                    ),
                    Err(error) => description("Couldn't update display layout", error)
                        .dyn_style(|s| s.text_color(color_scheme().error)),
                })))
                .child(
                    styled_button(
                        "Refresh",
                        ButtonStyle::text()
                            .trailing_icon(icons::REFRESH)
                            .disabled_when(move || busy.get()),
                    )
                    .on_click(move |_| refresh(None)),
                ),
        )
        .child(dyn_view(move || {
            let Some(original) = saved.get() else {
                return div().hidden();
            };
            let send = request.clone();
            editor(original.displays.clone(), selected, move |screens| {
                send(Some((original.clone(), screens)))
            })
            .disabled(move || busy.get())
        }))
}

fn editor(
    initial: Vec<Display>,
    selected: Signal<usize>,
    apply: impl Fn(Vec<Display>) + 'static,
) -> Div {
    let screens = signal(initial.clone());
    let active = memo(move || screens.with(|v| v[selected.get()].clone()));
    let message = signal(String::new());
    let error = memo(move || screens.with(|ds| problem(ds)));
    let baseline = signal(initial);
    let changed = memo(move || screens.with(|d| baseline.with(|saved| saved != d)));
    let coordinate = move |axis: usize| {
        bound_entry(
            message,
            None,
            move || active.get().position[axis].to_string(),
            move |value| {
                let n = value
                    .parse::<i32>()
                    .map_err(|_| "Enter a whole pixel coordinate.")?;
                screens.update(|v| v[selected.get()].position[axis] = n.into());
                message.set(String::new());
                Ok(())
            },
        )
    };
    let rotate = group(
        &["0°", "90°", "180°", "270°"],
        move |i| active.get().rotation as usize == i,
        move |i| {
            screens.update(|v| {
                let index = selected.get();
                let before = v[index].size();
                v[index].rotation = i as u32;
                if before != v[index].size() {
                    v[index].position = snap(v, index, v[index].position, 0);
                }
            })
        },
    );
    let mut buttons = row().flex_wrap().gap(6_f32);
    for (axis, label) in ["Row", "Column"].into_iter().enumerate() {
        buttons = buttons.child(text_button(label).on_click(move |_| {
            screens.update(|v| {
                let mut p = [0, 0];
                for d in v {
                    d.position = p;
                    p[axis] += d.size()[axis];
                }
            });
        }));
    }
    let controls = card()
        .child(
            row()
                .flex_wrap()
                .gap(12_f32)
                .child(div().flex_1().min_w(172.).child(text(move || {
                    let d = active.get();
                    let [w, h] = d.size();
                    format!("{}   ·   {w} × {h}", d.name)
                })))
                .child(rotate),
        )
        .child(
            row()
                .gap(10_f32)
                .flex_wrap()
                .child(description(
                    "Position",
                    "Top left in pixels. Left and up are negative.",
                ))
                .child("X")
                .child(coordinate(0))
                .child("Y")
                .child(coordinate(1)),
        );
    let actions = buttons
        .child(div().flex_1())
        .child(text_button("Reset").on_click(move |_| {
            screens.set(baseline.get());
            message.set(String::new());
        }))
        .child(
            styled_button(
                "Apply",
                ButtonStyle::filled()
                    .disabled_when(move || !changed.get() || error.get().is_some()),
            )
            .on_click(move |_| apply(screens.get())),
        );
    div()
        .flex()
        .flex_col()
        .gap(12_f32)
        .child(canvas(screens, selected))
        .child(controls)
        .child(
            row().gap(12_f32).flex_wrap().child(
                div()
                    .flex_1()
                    .text_size(13_f32)
                    .dyn_style(|s| s.text_color(color_scheme().error))
                    .child(text(move || {
                        error.get().map_or_else(|| message.get(), String::from)
                    })),
            ),
        )
        .child(actions)
}

#[derive(Clone, Copy, PartialEq)]
struct Fit {
    origin: [f32; 2],
    scale: f32,
}

fn fit(screens: &[Display], width: f32) -> Fit {
    let lo = [0, 1].map(|a| {
        screens
            .iter()
            .map(|d| d.position[a])
            .min()
            .expect("nonempty layout")
    });
    let span = [0, 1].map(|a| {
        (screens
            .iter()
            .map(|d| d.end(a))
            .max()
            .expect("nonempty layout")
            - lo[a]) as f32
    });
    let scale = ((width - 72.).max(1.) / span[0]).min(210. / span[1]);
    let origin = [0, 1].map(|a| ([width, 260.][a] - span[a] * scale) / 2. - lo[a] as f32 * scale);
    Fit { origin, scale }
}

fn canvas(screens: Screens, selected: Signal<usize>) -> Div {
    let width = signal(640.);
    let drag = signal(None::<(Fit, [i64; 2])>);
    let view = memo(move || match drag.get() {
        Some((fit, _)) => fit,
        None => screens.with(|v| fit(v, width.get())),
    });
    let mut area = div()
        .relative()
        .h(260.)
        .flex_none()
        .w_full()
        .rounded(22_f32)
        .overflow_clip()
        .dyn_style(|s| s.bg(color_scheme().surface_container))
        .on_resized(move |w, _| width.set_if_changed(w));
    for (i, display) in screens.get_untracked().into_iter().enumerate() {
        let panel = div()
            .absolute()
            .rounded(12_f32)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(6_f32)
            .overflow_clip()
            .cursor(CursorIcon::Grab)
            .dyn_style(move |s| {
                let Fit { origin, scale } = view.get();
                let c = color_scheme();
                let active = selected.get() == i;
                screens.with(|v| {
                    let d = &v[i];
                    let [w, h] = d.size();
                    s.left(origin[0] + d.position[0] as f32 * scale + 2.)
                        .top(origin[1] + d.position[1] as f32 * scale + 2.)
                        .w((w as f32 * scale - 4.).max(1.))
                        .h((h as f32 * scale - 4.).max(1.))
                        .bg(if active {
                            c.secondary_container
                        } else {
                            c.surface_container_highest
                        })
                        .border(2_f32)
                        .border_color(if active {
                            c.primary
                        } else {
                            c.on_surface_variant.with_alpha(0.35)
                        })
                        .text_color(if active { c.primary } else { c.on_surface })
                })
            })
            .child(div().text_size(26_f32).child((i + 1).to_string()))
            .child(
                div()
                    .text_size(13_f32)
                    .whitespace_nowrap()
                    .child(display.name.trim_end_matches("-Viewport").to_string()),
            )
            .on_click(move |_| selected.set(i))
            .on_grab(move |g| match g.phase {
                GrabPhase::Start => {
                    selected.set(i);
                    drag.set(Some((view.get(), screens.with(|v| v[i].position))));
                }
                GrabPhase::Move | GrabPhase::End => {
                    let Some((fit, p)) = drag.get() else {
                        return;
                    };
                    let delta = [g.total.x, g.total.y];
                    let target = [0, 1].map(|a| p[a] + (delta[a] / fit.scale).round() as i64);
                    screens
                        .update(|v| v[i].position = snap(v, i, target, (10. / fit.scale) as i64));
                    if g.phase == GrabPhase::End {
                        drag.set(None);
                    }
                }
                GrabPhase::Cancel => {
                    if let Some((_, p)) = drag.get() {
                        screens.update(|v| v[i].position = p);
                    }
                    drag.set(None);
                }
            });
        area = area.child(panel);
    }
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_snaps_to_free_edges_and_all_displays_must_be_reachable() {
        let screen = Display {
            name: String::new(),
            native: [3840, 2160],
            position: [0, 0],
            rotation: 0,
        };
        let mut screens = vec![
            screen.clone(),
            Display {
                position: [3840, 0],
                ..screen.clone()
            },
            Display {
                rotation: 1,
                ..screen
            },
        ];
        let position = snap(&screens, 2, [-2133, 12], 30);
        assert_eq!(position, [-2160, 0]);
        screens[2].position = position;
        assert_eq!(problem(&screens), None);
        screens[2].position = [-2160, 2160];
        assert!(
            problem(&screens).is_some(),
            "corners alone are not connected"
        );
        screens[2].position = [3600, 0];
        assert!(problem(&screens).is_some(), "overlaps are ambiguous");
        screens[2].position = snap(&screens, 2, [3850, -3845], 30);
        assert_eq!(screens[2].position, [3840, -3840]);
        assert_eq!(problem(&screens), None);
    }

    #[test]
    fn apply_and_reopen_a_rotated_display_without_overwriting_a_newer_layout()
    -> Result<(), Box<dyn std::error::Error>> {
        use axial_wl::{OutputMode, WaylandControl};
        use std::{os::unix::net::UnixStream, thread, time::Instant};
        use wayland_server::ListeningSocket;
        let dir = tempfile::tempdir()?;
        let socket = dir.path().join("wayland");
        let listener = ListeningSocket::bind_absolute(socket.clone())?;
        let file = dir.path().join("outputs.json");
        let mode = OutputMode {
            width: 3840,
            height: 2160,
            refresh_millihz: 60000,
        };
        let mut server =
            WaylandControl::new("A", mode, &Default::default(), Default::default(), "seat0")?;
        server.enable_output_management(file.clone(), Default::default());
        server.add_output("B", mode)?;
        let client = thread::spawn(move || {
            let request = |change| {
                let stream = UnixStream::connect(&socket).expect("private socket");
                protocol::request(
                    wayland_client::Connection::from_socket(stream).expect("client"),
                    change,
                )
            };
            let original = request(None).expect("query");
            let mut next = original.displays.clone();
            next[1].rotation = 1;
            next[1].position = [-2160, 0];
            let saved = request(Some((original.clone(), next.clone()))).expect("apply");
            assert_eq!(saved.displays, next);
            assert!(request(Some((original.clone(), original.displays))).is_err());
            assert_eq!(request(None).expect("reopen").displays, next);
        });
        let start = Instant::now();
        while !client.is_finished() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "display management stalled"
            );
            server.accept(&listener, |_| None)?;
            server.dispatch();
            server.flush()?;
            thread::sleep(Duration::from_millis(1));
        }
        client.join().expect("client result");
        assert!(file.exists());
        Ok(())
    }
}
