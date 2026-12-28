use super::*;
use anti_webui_md3e::components::radio_button;
use axial_config::{
    OutputConfig,
    display::{DisplayChoice as Connector, DisplayChoices, GpuChoice, Subpixel},
};

pub(super) fn section(page: Signal<Page>) -> Div {
    let link = move |target: Page| {
        let (title, hint, icon) = target.details();
        field_row()
            .focusable()
            .cursor(CursorIcon::Pointer)
            .sheet(|| {
                let c = color_scheme();
                Rc::new(
                    Sheet::default()
                        .hover(|s| s.bg(c.surface_container_high))
                        .focus_visible(|s| {
                            s.outline(2_f32)
                                .outline_offset(-2_f32)
                                .outline_color(c.primary)
                        }),
                )
            })
            .child(sized_icon(icon, 24.).dyn_style(|s| s.text_color(color_scheme().primary)))
            .child(description(title, hint))
            .children(match target {
                Page::Layout | Page::Scheduling => Some(badge("15-second preview")),
                Page::Startup => Some(restart_badge()),
                Page::Shaders => Some(badge("Applies after saving")),
                _ => None,
            })
            .child(sized_icon(icons::CHEVRON_RIGHT, 22.))
            .on_click(move |_| page.set(target))
    };
    column(24.)
        .child(super::section(
            "Displays",
            rows().child(link(Page::Layout)).child(link(Page::Startup)),
        ))
        .child(super::section(
            "Rendering",
            rows()
                .child(link(Page::Scheduling))
                .child(link(Page::Shaders)),
        ))
}

pub(super) fn startup(draft: Draft) -> Div {
    let refresh = signal(());
    div().child(dyn_view(move || {
        refresh.get();
        let header = wrap(12.)
            .child(caption("Auto-saved for the next session.").flex_1())
            .child(reset(draft, |p, _| p.gpu.is_some(), |p, _| p.gpu = None))
            .child(
                styled_button("Refresh", ButtonStyle::text().trailing_icon(icons::REFRESH))
                    .on_click(move |_| refresh.set(())),
            );
        let mut displays = column(16.);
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
        column(24.)
            .child(startup_section(
                "Rendering GPU",
                card().child(header).child(device_list(draft, gpus)),
            ))
            .child(startup_section(
                "Physical displays",
                displays.child(display_list(draft, ports)),
            ))
            .child(panels)
    }))
}

fn discover() -> Result<DisplayChoices, Box<dyn std::error::Error>> {
    let data = crate::query_axial(["--display-choices"])?;
    Ok(serde_json::from_slice(&data)?)
}

fn device_list(draft: Draft, devices: Result<Vec<GpuChoice>, String>) -> Div {
    let mut list = column(6.);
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

// Rebuild rows only when their order or membership changes.
pub(super) fn configured_displays(draft: Draft) -> Memo<Vec<String>> {
    memo(move || {
        draft
            .get()
            .outputs
            .iter()
            .map(|o| o.connector.clone())
            .collect()
    })
}

fn display_list(draft: Draft, ports: Vec<Connector>) -> Div {
    let selected = configured_displays(draft);
    div().child(dyn_view(move || {
        let names = selected.get();
        let mut rows = rows();
        let mut header = field_row();
        if names.is_empty() {
            header = header.child(description(
                "Automatic", "Use all connected displays.",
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
                    "All selected displays must be connected at startup.",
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
            let mut line = wrap(12.).justify_end().child(description(title, role)).child(restart_badge());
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
            rows = rows.child(card().rounded(5_f32).child(line).child(choices).child(origin(draft, index)));
        }
        for port in ports.iter().filter(|port| !names.iter().any(|n| port.matches(n))) {
            let mode = port.mode.as_ref()
                .map(|&[w, h, mhz]| format!("{w} × {h}  ·  {:.2} Hz", f64::from(mhz) / 1000.))
                .unwrap_or_else(|e| e.to_string());
            let mut line = field_row().child(description(&port.qualified, mode));
            if !names.is_empty() {
                let add = output(port);
                line = line.child(restart_badge()).child(text_button("Add").on_click(move |_| {
                    draft.change(|p| p.outputs.push(add.clone()));
                }));
            }
            rows = rows.child(line);
        }
        rows
    }))
}

fn output(port: &Connector) -> OutputConfig {
    OutputConfig::new(port.name.clone())
}

fn rates(draft: Draft, index: usize, port: &Connector) -> Div {
    let rates = port.refresh_rates.clone();
    let choices = std::iter::once((None, "Auto".to_owned())).chain(
        rates
            .iter()
            .map(|&hz| (std::num::NonZeroU32::new(hz), format!("{hz} Hz"))),
    );
    let selected = memo(move || draft.get().outputs.get(index).and_then(|o| o.hz));
    column(8.)
        .child(group(
            choices,
            move |hz| selected.get() == hz,
            move |hz| draft.change(|p| p.outputs[index].hz = hz),
        ))
        .child(dyn_view(move || {
            if let Some(hz) = selected.get()
                && !rates.contains(&hz.get())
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
    let line = wrap(16.).justify_end().child(description(
        "World origin",
        "Bottom-left of this Viewport in pixels.",
    ));
    let mut fields = row().gap(12_f32).child(reset(
        draft,
        move |p, _| p.outputs.get(index).is_some_and(|o| o.origin.is_some()),
        move |p, _| p.outputs[index].origin = None,
    ));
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
    line.child(fields)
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
        let mut panels = column(16.);
        let mut list = card().child(caption(
            "Clockwise at startup. A saved display layout takes precedence.",
        ));
        for port in &rotations {
            let name = signal(port.clone());
            let current = memo(move || draft.get().rotations.get(&name.get()).copied());
            list = list.child(
                wrap(10.)
                    .child(div().flex_1().child(port.clone()))
                    .child(reset(
                        draft,
                        move |_, _| current.get().is_some(),
                        move |p, _| {
                            p.rotations.remove(&name.get());
                        },
                    ))
                    .child(group(
                        [(0,"0°"),(90,"90°"),(180,"180°"),(270,"270°")],
                        move |degrees| current.get().unwrap_or_default() == degrees,
                        move |degrees| {
                            draft.change(|p| {
                                p.rotations.insert(name.get(), degrees);
                            })
                        },
                    )),
            );
        }
        if !rotations.is_empty() {
            panels = panels.child(startup_section("Initial rotation", list));
        }
        if layouts.is_empty() {
            return panels;
        }
        let mut pixels = card().child(caption(
            "Auto uses the driver. Choose the panel's native order before rotation. V means vertical.",
        ));
        let orders = [
            (None,"Auto"), (Some(Subpixel::Rgb),"RGB"), (Some(Subpixel::Bgr),"BGR"),
            (Some(Subpixel::Vrgb),"VRGB"), (Some(Subpixel::Vbgr),"VBGR"), (Some(Subpixel::None),"None"),
        ];
        for port in layouts {
            let name = signal(port.clone());
            let current = memo(move || draft.get().subpixel.get(&name.get()).copied());
            pixels = pixels.child(
                wrap(10.)
                    .child(div().flex_1().child(port))
                    .child(group(
                        orders,
                        move |order| current.get() == order,
                        move |order| draft.change(|p| {
                            if let Some(value) = order {
                                p.subpixel.insert(name.get(), value);
                            } else {
                                p.subpixel.remove(&name.get());
                            }
                        }),
                    )),
            );
        }
        panels.child(startup_section("Subpixel layout", pixels))
    }))
}
