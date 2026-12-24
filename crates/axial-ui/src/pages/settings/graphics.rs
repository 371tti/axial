use super::*;
use anti_webui_md3e::components::radio_button;

pub(super) fn section(draft: Draft) -> Div {
    let refresh = signal(());
    let header = row()
        .gap(12_f32)
        .child(description(
            "Choose a renderer",
            "Changes apply the next time Axial starts.",
        ))
        .child(reset(draft, |p, _| p.gpu.is_some(), |p, _| p.gpu = None))
        .child(
            styled_button("Refresh", ButtonStyle::text().trailing_icon(icons::REFRESH))
                .on_click(move |_| refresh.set(())),
        );

    card().child(header).child(dyn_view(move || {
        refresh.get();
        device_list(draft)
    }))
}

fn device_list(draft: Draft) -> Div {
    let mut list = div().flex().flex_col().gap(6_f32);
    let devices = match axial_core::gpu_choices() {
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
        "Prefer direct rendering on the GPU driving your displays.".into(),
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
