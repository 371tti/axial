use super::*;
use anti_webui_md3e::components::radio_button;
use axial_config::{
    OutputConfig,
    display::{DisplayChoice as Connector, DisplayChoices, GpuChoice, Subpixel},
};

pub(super) fn section(draft: Draft) -> Div {
    let selected = signal(0);
    div()
        .flex()
        .flex_col()
        .gap(16_f32)
        .child(group(
            &["Arrange displays", "GPU and startup"],
            move |i| selected.get() == i,
            move |i| selected.set(i),
        ))
        .child(dyn_view(move || {
            if selected.get() == 0 {
                layout::section()
            } else {
                startup(draft)
            }
        }))
}

fn startup(draft: Draft) -> Div {
    let refresh = signal(());
    div().child(dyn_view(move || {
        refresh.get();
        let header = row()
            .flex_wrap()
            .gap(12_f32)
            .child(restart_badge())
            .child(div().flex_1())
            .child(reset(draft, |p, _| p.gpu.is_some(), |p, _| p.gpu = None))
            .child(
                styled_button("Refresh", ButtonStyle::text().trailing_icon(icons::REFRESH))
                    .on_click(move |_| refresh.set(())),
            );
        let mut displays = card();
        let DisplayChoices { ports, gpus } = match discover() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                return displays
                    .child(header)
                    .child(description("Display discovery failed", error.to_string()));
            }
        };
        let ports = match ports {
            Ok(ports) => ports,
            Err(e) => {
                displays = displays.child(description("Display discovery failed", e.to_string()));
                Vec::new()
            }
        };
        let panels = panel_settings(draft, &ports);
        div()
            .flex()
            .flex_col()
            .gap(16_f32)
            .child(caption("Rendering GPU"))
            .child(card().child(header).child(device_list(draft, gpus)))
            .child(caption("Physical displays"))
            .child(displays.child(display_list(draft, ports)))
            .child(panels)
    }))
}

fn discover() -> Result<DisplayChoices, Box<dyn std::error::Error>> {
    let data = crate::query_axial(["--display-choices"])?;
    Ok(serde_json::from_slice(&data)?)
}

fn device_list(draft: Draft, devices: Result<Vec<GpuChoice>, String>) -> Div {
    let mut list = div().flex().flex_col().gap(6_f32);
    let devices = match devices {
        Ok(devices) => devices,
        Err(error) => {
            list = list.child(description("GPU discovery failed", error.to_string()));
            Vec::new()
        }
    };
    let devices = Rc::new(devices);
    let choices = Rc::clone(&devices);
    // Zero is Automatic. A missing configured GPU must not look like Automatic.
    let selected = memo(move || {
        let prefs = draft.get();
        let Some(path) = &prefs.gpu else {
            return Some(0);
        };
        choices
            .iter()
            .position(|gpu| gpu.matches(path))
            .map(|i| i + 1)
    });
    let option = |index, path: Option<PathBuf>, title: &str, detail: String| {
        let active = memo(move || selected.get() == Some(index));
        let choose = move || {
            if !active.get() {
                draft.change(|p| p.gpu = path.clone());
            }
        };
        let click = choose.clone();
        let radio = radio_button(Binding::new(move || active.get(), move |_| choose()), true);
        row()
            .flex_none()
            .px(12_f32)
            .py(16_f32)
            .gap(12_f32)
            .cursor(CursorIcon::Pointer)
            .transition(Transition::ms(140).ease_out())
            .sheet(move || {
                let c = color_scheme();
                let bg = if active.get() {
                    c.secondary_container
                } else {
                    c.surface_container_high
                };
                Rc::new(
                    Sheet::new(|s| s.bg(bg).rounded(15_f32))
                        .hover(|s| s.bg(bg.mix(c.on_surface, 0.06))),
                )
            })
            .child(radio)
            .child(description(title, detail))
            .on_click(move |_| click())
    };
    list = list.child(option(
        0,
        None,
        "Automatic",
        "Prefer a GPU that supports all displays and transfers fewer pixels.".into(),
    ));
    for (i, gpu) in devices.iter().enumerate() {
        let ports = if gpu.ports.is_empty() {
            "No displays connected".into()
        } else {
            gpu.ports.join(", ")
        };
        list = list.child(option(
            i + 1,
            Some(gpu.path.clone()),
            &gpu.name,
            format!("{}  ·  {ports}\n{}", gpu.description, gpu.path.display()),
        ));
    }
    list.child(dyn_view(move || {
        if selected.get().is_none()
            && let Some(path) = &draft.get().gpu
        {
            return div()
                .p(12_f32)
                .dyn_style(|s| s.text_color(color_scheme().error))
                .child(format!(
                    "{} is unavailable. Choose Automatic or reconnect the GPU before restarting.",
                    path.display()
                ));
        }
        div().hidden()
    }))
}

fn display_list(draft: Draft, ports: Vec<Connector>) -> Div {
    // Rebuild rows only when their order or membership changes.
    let selected = memo(move || {
        draft
            .get()
            .outputs
            .iter()
            .map(|o| o.connector.clone())
            .collect::<Vec<_>>()
    });
    div().child(dyn_view(move || {
        let names = selected.get();
        let mut rows = div().flex().flex_col().gap(16_f32);
        let mut header = row().flex_wrap().gap(12_f32);
        if names.is_empty() {
            header = header.child(description(
                "Automatic", "Use all connected displays. Changes apply after restart.",
            ));
            if !ports.is_empty() {
                let outputs = ports.iter().map(output).collect::<Vec<_>>();
                header = header.child(text_button("Customize").on_click(move |_| {
                    draft.change(|p| p.outputs.clone_from(&outputs));
                }));
            }
        } else {
            header = header
                .child(description(
                    "Fixed selection",
                    "All selected displays must be connected at startup. Changes apply after restart.",
                ))
                .child(text_button("Use automatic").on_click(move |_| {
                    draft.change(|p| p.outputs.clear());
                }));
        }
        rows = rows.child(header);
        for (index, name) in names.iter().enumerate() {
            let port = ports.iter().find(|p| p.matches(name));
            let title = port.map_or(name, |p| &p.qualified);
            let role = if index == 0 { "Primary" } else { "Additional display" };
            let mut line = row().flex_wrap().gap(8_f32).child(description(title, role));
            if index != 0 {
                line = line.child(text_button("Make primary").on_click(move |_| {
                    draft.change(|p| p.outputs[..=index].rotate_right(1));
                }));
            }
            if names.len() > 1 {
                line = line.child(text_button("Remove").on_click(move |_| {
                    draft.change(|p| { p.outputs.remove(index); });
                }));
            }
            let choices = match port {
                Some(port) => rates(draft, index, port),
                None => div().dyn_style(|s| s.text_color(color_scheme().error))
                    .child("Unavailable. Reconnect this display or change the selection before restarting."),
            };
            rows = rows.child(line).child(choices).child(origin(draft, index));
        }
        for port in ports.iter().filter(|port| !names.iter().any(|n| port.matches(n))) {
            let mode = port.mode.as_ref()
                .map(|&[w, h, mhz]| format!("{w} × {h}  ·  {:.2} Hz", f64::from(mhz) / 1000.))
                .unwrap_or_else(|e| e.to_string());
            let mut line = row().gap(8_f32).child(description(&port.qualified, mode));
            if !names.is_empty() {
                let add = output(port);
                line = line.child(text_button("Add").on_click(move |_| {
                    draft.change(|p| p.outputs.push(add.clone()));
                }));
            }
            rows = rows.child(line);
        }
        rows
    }))
}

fn output(port: &Connector) -> OutputConfig {
    OutputConfig {
        connector: port.name.clone(),
        hz: None,
        origin: None,
    }
}

fn rates(draft: Draft, index: usize, port: &Connector) -> Div {
    let mut labels = vec!["Auto".to_string()];
    let hz = port.refresh_rates.clone();
    labels.extend(hz.iter().map(|rate| format!("{rate} Hz")));
    let rates = signal(hz);
    let selected = memo(move || draft.get().outputs.get(index).and_then(|o| o.hz));
    let rate = move |i: usize| {
        i.checked_sub(1)
            .and_then(|j| std::num::NonZeroU32::new(rates.get()[j]))
    };
    div()
        .flex()
        .flex_col()
        .gap(8_f32)
        .child(group(
            &labels,
            move |i| selected.get() == rate(i),
            move |i| draft.change(|p| p.outputs[index].hz = rate(i)),
        ))
        .child(dyn_view(move || {
            if let Some(hz) = selected.get()
                && !rates.get().contains(&hz.get())
            {
                return div()
                    .dyn_style(|s| s.text_color(color_scheme().error))
                    .child(format!(
                        "{hz} Hz is unavailable at the preferred resolution."
                    ));
            }
            div().hidden()
        }))
}

fn origin(draft: Draft, index: usize) -> Div {
    let line = row().flex_wrap().gap(10_f32).child(description(
        "World origin",
        "Bottom-left of this Viewport in pixels.",
    ));
    let mut fields = row().gap(10_f32);
    for (axis, label) in ["X", "Y"].into_iter().enumerate() {
        fields = fields.child(label).child(entry(
            draft,
            Some("Auto"),
            move |p| {
                p.outputs
                    .get(index)
                    .and_then(|o| o.origin)
                    .map(|xy| xy[axis].to_string())
                    .unwrap_or_default()
            },
            move |s| {
                let n = s
                    .parse::<i64>()
                    .map_err(|_| "Enter a whole number of pixels")?;
                draft.change(|p| p.outputs[index].origin.get_or_insert([0, 0])[axis] = n);
                Ok(())
            },
        ));
    }
    line.child(fields).child(reset(
        draft,
        move |p, _| p.outputs.get(index).is_some_and(|o| o.origin.is_some()),
        move |p, _| p.outputs[index].origin = None,
    ))
}

fn panel_settings(draft: Draft, ports: &[Connector]) -> Div {
    use std::collections::BTreeSet;
    let connected: Vec<_> = ports
        .iter()
        .map(|p| (p.name.clone(), p.qualified.clone()))
        .collect();
    let names = memo(move || {
        let config = draft.get();
        let mut rotations: BTreeSet<_> = config.rotations.keys().cloned().collect();
        let mut layouts: BTreeSet<_> = config.subpixel.keys().cloned().collect();
        for (name, qualified) in &connected {
            rotations.insert(name.clone());
            if !layouts.contains(qualified) {
                layouts.insert(name.clone());
            }
        }
        (rotations, layouts)
    });
    div().child(dyn_view(move || {
        let (rotations, layouts) = names.get();
        let mut panels = div().flex().flex_col().gap(16_f32);
        let mut list = card().child(description(
            "Initial rotation",
            "Clockwise at startup. A saved display layout takes precedence.",
        ));
        let degrees = [0, 90, 180, 270];
        for port in &rotations {
            let name = signal(port.clone());
            let current = memo(move || draft.get().rotations.get(&name.get()).copied());
            list = list.child(
                row()
                    .gap(10_f32)
                    .flex_wrap()
                    .child(div().flex_1().child(port.clone()))
                    .child(reset(
                        draft,
                        move |_, _| current.get().is_some(),
                        move |p, _| {
                            p.rotations.remove(&name.get());
                        },
                    ))
                    .child(group(
                        &["0°", "90°", "180°", "270°"],
                        move |i| current.get().unwrap_or_default() == degrees[i],
                        move |i| {
                            draft.change(|p| {
                                p.rotations.insert(name.get(), degrees[i]);
                            })
                        },
                    )),
            );
        }
        if !rotations.is_empty() {
            panels = panels.child(list);
        }
        if layouts.is_empty() {
            return panels;
        }
        let mut pixels = card().child(description(
            "Subpixel layout",
            "Auto uses the driver. Choose the panel's native order before rotation. V means vertical.",
        ));
        let orders = [
            None, Some(Subpixel::Rgb), Some(Subpixel::Bgr),
            Some(Subpixel::Vrgb), Some(Subpixel::Vbgr), Some(Subpixel::None),
        ];
        for port in layouts {
            let name = signal(port.clone());
            let order = memo(move || draft.get().subpixel.get(&name.get()).copied());
            pixels = pixels.child(
                row().gap(10_f32).flex_wrap()
                    .child(div().flex_1().child(port))
                    .child(group(
                        &["Auto", "RGB", "BGR", "VRGB", "VBGR", "None"],
                        move |i| order.get() == orders[i],
                        move |i| draft.change(|p| {
                            if let Some(value) = orders[i] {
                                p.subpixel.insert(name.get(), value);
                            } else {
                                p.subpixel.remove(&name.get());
                            }
                        }),
                    )),
            );
        }
        panels.child(pixels)
    }))
}
