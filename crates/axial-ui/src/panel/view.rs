use super::{Action, Details, Panel, row};
use anti_webui::prelude::*;
use anti_webui_md3e::{ColorScheme, color_scheme, components::sized_icon, icons};
use axial_management::{Plan, PlanKind, Rect, SessionCommand, State, command::Candidate};

const ICON: &[u8] = include_bytes!("../../../../images/axial.svg");

impl Panel {
    pub(super) fn view(self, width: f32, height: f32) -> Div {
        let palette = memo(move || self.config.with(|c| c.colors()));
        crate::theme::follow(move || palette.get());
        let input = self.input;
        let field = text_input()
            .node_ref(input)
            .value(signal(self.editor.with_untracked(|e| e.line.text.clone())))
            .on_input(move |_| {
                self.read_input();
            })
            .on_pointer_up(move |_| {
                self.read_input();
            })
            .on_key_down(move |event| self.key(event));
        request_frame(move |_| {
            input.focus();
            input.select_end()
        });
        let hints = dyn_view(move || {
            let c = color_scheme();
            let key = move |action| {
                row()
                    .h(24.)
                    .px(8_f32)
                    .rounded(7_f32)
                    .border(1_f32)
                    .border_color(c.outline_variant)
                    .child(self.config.with(|cfg| cfg.label(action).to_owned()))
            };
            let mut hints = row()
                .gap(8_f32)
                .text_size(13_f32)
                .text_color(c.on_surface_variant);
            if width > 520. {
                if self.highlight().is_some() {
                    hints = hints.child(key(Action::Apply)).child("Complete");
                } else if self.live && self.plan.with(Result::is_ok) {
                    hints = hints
                        .child(key(Action::Apply))
                        .child(if self.info.get().is_some() {
                            "Refresh"
                        } else {
                            "Run"
                        });
                } else if self.candidates.with(|items| !items.is_empty()) {
                    hints = hints.child(key(Action::Next)).child("Complete");
                }
            }
            hints.child(
                key(Action::Cancel)
                    .hover(move |s| s.bg(c.surface_container_high))
                    .on_click(move |_| self.cancel()),
            )
        });
        let header = row()
            .flex_none()
            .h(68.)
            .pl(15_f32)
            .pr(22_f32)
            .gap(14_f32)
            .child(img(ICON).w(38.).h(38.))
            .child(
                field
                    .flex_1()
                    .min_w(0.)
                    .text_size(19_f32)
                    .dyn_style(move |s| s.caret_color(color_scheme().primary))
                    .placeholder("Type a command"),
            )
            .child(hints);

        // Keep the input mounted. Only the clip moves between layouts. Grow the layer once
        // before revealing more rows, and release the unused area when shrinking finishes.
        let target = signal(0_f32);
        let visible = animated(0_f32);
        let reserved = signal(0_f32);
        let watching = memo(move || self.info.with(|i| matches!(i, Some(Details::Stats(_)))));
        let results = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .on_resized(move |_, h| {
                if target.get_untracked() == h {
                    return;
                }
                if target.get_untracked() == 0. {
                    visible.set(h)
                } else {
                    visible.to(h, Transition::ms(135).ease_out())
                }
                target.set(h);
            })
            .child(dyn_view(move || {
                if watching.get() {
                    self.stats(width, (height - 91.).max(48.))
                } else {
                    self.results(width, height)
                }
            }));
        effect(move || {
            let h = target.get();
            if h > reserved.get_untracked() || h == visible.get() {
                reserved.set_if_changed(h)
            }
        });
        let clip = div()
            .flex()
            .flex_col()
            .overflow_clip()
            .flex_none()
            .dyn_style(move |s| {
                if target.get() > 0. {
                    s.h(visible.get())
                        .opacity((visible.get() / target.get()).clamp(0.45, 1.))
                } else {
                    s
                }
            })
            .child(results);
        let panel = div()
            .flex()
            .flex_none()
            .flex_col()
            .w_full()
            .rounded(26_f32)
            .font_family(
                self.config
                    .with_untracked(|cfg| cfg.style.font.clone())
                    .as_str(),
            )
            .border(1_f32)
            .overflow_clip()
            .dyn_style(move |s| {
                let c = color_scheme();
                s.text_color(c.on_surface)
                    .bg(c.surface_container)
                    .border_color(c.outline_variant)
            })
            .child(header)
            .child(clip);
        div()
            .w_full()
            .max_w(width)
            .flex_none()
            .flex()
            .flex_col()
            .dyn_style(move |s| s.min_h(70. + reserved.get()))
            .child(panel)
    }

    fn results(self, width: f32, height: f32) -> Div {
        let available = (height - 91.).max(48.);
        if let Some(Details::Window(info)) = self.info.get() {
            return self.details(&info, width, available);
        }
        let state = self.state.get();
        let items = self.candidates.get();
        let selected = memo(move || self.cycle.with(|c| c.as_ref().map(|choice| choice.index)));
        let c = color_scheme();
        let preview = self.config.with(|cfg| cfg.preview);
        let empty = items.is_empty();
        let split = width >= 620.;
        let mut body = div().flex().p(10_f32).gap(8_f32);
        body = if split {
            body.flex_row()
        } else {
            body.flex_col()
        };
        let diagram_present = memo(move || {
            preview
                && self
                    .plan
                    .with(|p| p.as_ref().is_ok_and(|p| !p.tiles.is_empty()))
        });
        let side = split && !empty;
        let limit = if !split && !empty {
            available * 0.48
        } else {
            available
        };
        if !empty {
            let mut list = div().flex().flex_col().gap(2_f32);
            if split {
                list = list.flex_1().min_w(0.)
            }
            list = list.overflow_y_scroll().dyn_style(move |s| {
                let room = if !split && diagram_present.get() {
                    limit
                } else {
                    available
                };
                s.max_h(room.min(304.))
            });
            let rows: Vec<_> = items.iter().map(|_| node_ref()).collect();
            for (i, item) in items.iter().enumerate() {
                list = list.child(
                    candidate(&state, item, move || selected.get() == Some(i), c)
                        .node_ref(rows[i])
                        .on_click(move |_| self.pick(Some(i), false, false)),
                );
            }
            effect(move || {
                if let Some(i) = selected.get() {
                    rows[i].scroll_into_view()
                }
            });
            body = body.child(list);
        } else {
            body = body.justify_center();
        }
        let w = if side {
            (width * 0.44).min(330.)
        } else {
            (width - 22.).clamp(50., 480.)
        };
        body = body.child(dyn_view(move || {
            let plan = self.plan.get();
            let message = self.error.get().or_else(|| {
                if empty {
                    plan.as_ref().err().cloned()
                } else {
                    None
                }
            });
            if let Some(reason) = message {
                return row()
                    .flex_1()
                    .min_w(0.)
                    .p(12_f32)
                    .gap(10_f32)
                    .text_color(c.error)
                    .child(sized_icon(icons::ERROR, 20.))
                    .child(text(reason).flex_1());
            }
            match plan {
                Ok(plan) if diagram_present.get() => row()
                    .flex_none()
                    .justify_center()
                    .child(diagram(&state, &plan, w, limit, c)),
                Ok(plan) if empty => {
                    let help = match plan.kind {
                        _ if !self.live => "Preview only",
                        PlanKind::Session(SessionCommand::Stats(_)) => {
                            "Show live rendering statistics"
                        }
                        PlanKind::Session(SessionCommand::WindowPriority(_, None)) => {
                            "Restore focus-based window priority"
                        }
                        PlanKind::Session(SessionCommand::ViewportPriority(_, None)) => {
                            "Restore configured viewport priority"
                        }
                        PlanKind::Session(SessionCommand::WindowPriority(_, Some(_))) => {
                            "Set window priority regardless of focus"
                        }
                        PlanKind::Session(SessionCommand::ViewportPriority(_, Some(_))) => {
                            "Override viewport priority for this session"
                        }
                        _ => self.editor.with(|e| {
                            crate::command_help(e.line.text.split_whitespace().next().unwrap_or(""))
                                .unwrap_or("Ready")
                        }),
                    };
                    row().p(12_f32).text_color(c.on_surface_variant).child(help)
                }
                _ => div().hidden(),
            }
        }));
        div()
            .flex()
            .flex_col()
            .overflow_clip()
            .child(div().h(1.).mx(20.).bg(c.outline_variant))
            .child(body)
    }
}
fn candidate(
    state: &State,
    item: &Candidate,
    active: impl Fn() -> bool + Copy + 'static,
    c: ColorScheme,
) -> Div {
    let window = state.window(item.id);
    let icon = if window.is_some() {
        icons::WEB_ASSET
    } else {
        match item.label.as_str() {
            "move" => icons::CENTER_FOCUS_STRONG,
            "call" => icons::MOVE_TO_INBOX,
            "place" => icons::OPEN_WITH,
            "resize" => icons::ASPECT_RATIO,
            "maximize" => icons::OPEN_IN_FULL,
            "fullscreen" => icons::FULLSCREEN,
            "minimize" => icons::MINIMIZE,
            "restore" => icons::FLIP_TO_FRONT,
            "close" => icons::CLOSE,
            "disconnect" => icons::LINK_OFF,
            "kill" => icons::CANCEL,
            "settings" => icons::SETTINGS,
            "info" => icons::INFO,
            "stats" => icons::BAR_CHART,
            "blur" | "on" | "off" | "auto" => icons::BLUR_ON,
            "priority" => icons::FLIP_TO_FRONT,
            "viewport" => icons::ASPECT_RATIO,
            "reload" => icons::REFRESH,
            "debug" | "damage" => icons::BUG_REPORT,
            _ => icons::KEYBOARD_TAB,
        }
    };
    let mut r = row()
        .h(49.0)
        .flex_none()
        .px(14_f32)
        .gap(12_f32)
        .rounded(16_f32)
        .dyn_style(move |s| {
            if active() {
                s.bg(c.secondary_container)
            } else {
                s
            }
        })
        .hover(move |s| s.bg(c.surface_container_high))
        .child(sized_icon(icon, 20.0).dyn_style(move |s| {
            s.text_color(if active() {
                c.primary
            } else {
                c.on_surface_variant
            })
        }));
    if let Some(win) = window {
        let detail = match item.label.split_once(" → ") {
            Some((matched, _)) if !matched.starts_with('#') => {
                format!("{matched}  ·  {}", win.title)
            }
            _ => win.title.clone(),
        };
        r = r
            .child(
                div()
                    .max_w(152.0)
                    .overflow_clip()
                    .whitespace_nowrap()
                    .child(text(win.name.clone()).text_size(16_f32)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(0.0)
                    .overflow_clip()
                    .whitespace_nowrap()
                    .child(
                        text(detail)
                            .text_size(14_f32)
                            .text_color(c.on_surface_variant),
                    ),
            )
            .child(
                text(format!("#{}", win.id))
                    .text_size(14_f32)
                    .dyn_style(move |s| {
                        s.text_color(if active() {
                            c.primary
                        } else {
                            c.on_surface_variant
                        })
                    }),
            );
    } else if let Some(help) = crate::command_help(&item.label) {
        r = r
            .child(
                div()
                    .w(118.)
                    .child(text(item.label.clone()).text_size(16_f32)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(0.)
                    .text_size(14_f32)
                    .text_color(c.on_surface_variant)
                    .child(help),
            );
    } else {
        r = r.child(text(item.label.clone()).text_size(16_f32));
    }
    r
}

fn diagram(state: &State, plan: &Plan, width: f32, height: f32, c: ColorScheme) -> Div {
    let view = plan.destination().unwrap_or(plan.view);
    let mut lo = view.origin();
    let mut hi = view.end();
    for tile in &plan.tiles {
        for i in 0..2 {
            lo[i] = lo[i].min(tile.rect.origin()[i]);
            hi[i] = hi[i].max(tile.rect.end()[i]);
        }
    }
    let [w, h] = [0, 1].map(|i| hi[i].abs_diff(lo[i]) as f32);
    let scale = ((width - 28.0) / w).min((height - 28.).clamp(1., 232.) / h);
    let position = |r: Rect| {
        let x = r.origin()[0].abs_diff(lo[0]) as f32 * scale;
        let y = hi[1].abs_diff(r.end()[1]) as f32 * scale;
        let [a, b] = r.size().map(|d| d as f32 * scale);
        div().absolute().left(x).top(y).w(a).h(b)
    };
    let mut map = div().relative().w(w * scale).h(h * scale);
    for tile in &plan.tiles {
        let Some(window) = tile.id.and_then(|id| state.window(id)) else {
            continue;
        };
        let [nx, ny] = [0, 1].map(|i| tile.rect.size()[i] / state.grid[i]);
        map = map.child(
            position(tile.rect).p(3_f32).child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .rounded(9_f32)
                    .bg(c.secondary_container)
                    .overflow_clip()
                    .gap(4_f32)
                    .child(
                        text(format!("{} #{}", window.name, window.id))
                            .whitespace_nowrap()
                            .text_size(14_f32),
                    )
                    .child(
                        text(format!("{nx} × {ny}"))
                            .text_size(12_f32)
                            .text_color(c.primary),
                    ),
            ),
        );
    }
    map = map.child(
        position(view)
            .border(1_f32)
            .border_color(c.primary)
            .rounded(12_f32),
    );
    div()
        .flex()
        .flex_col()
        .items_center()
        .p(14_f32)
        .rounded(18_f32)
        .bg(c.surface)
        .child(map)
}
