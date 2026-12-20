//! XKB names are the stored values. The system registry only supplies suggestions.
use super::*;
use anti_webui_md3e::components::{TextFieldStyle, dialog, outlined_text_field};
use axial_core::KeyboardConfig;
use roxmltree::{Document, Node, ParsingOptions};
use xkbcommon::xkb;

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Layout,
    Variant,
    Model,
    Options,
}

impl Field {
    fn value(self, k: &KeyboardConfig) -> &str {
        match self {
            Self::Layout => &k.layout,
            Self::Variant => &k.variant,
            Self::Model => &k.model,
            Self::Options => &k.options,
        }
    }

    fn set(self, k: &mut KeyboardConfig, value: String) {
        match self {
            Self::Layout => {
                // XKB pairs each variant with the layout at the same comma-separated position.
                k.variant = k
                    .layout
                    .split(',')
                    .zip(value.split(','))
                    .zip(k.variant.split(','))
                    .map(|((old, new), variant)| if old == new { variant } else { "" })
                    .collect::<Vec<_>>()
                    .join(",")
                    .trim_end_matches(',')
                    .to_owned();
                k.layout = value;
            }
            Self::Variant => k.variant = value,
            Self::Model => k.model = value,
            Self::Options => k.options = value,
        }
    }

    fn select(self, k: &mut KeyboardConfig, index: usize, choice: &Choice, entries: &[Choice]) {
        let value = match self {
            Self::Options => toggle(&k.options, choice, entries),
            Self::Model => choice.code.clone(),
            Self::Layout | Self::Variant => {
                let mut values: Vec<_> = self.value(k).split(',').collect();
                values.resize(k.layout.split(',').count(), "");
                values[index] = &choice.code;
                let joined = values.join(",");
                if self == Self::Variant {
                    joined.trim_end_matches(',').to_owned()
                } else {
                    joined
                }
            }
        };
        self.set(k, value);
    }
}

struct Choice {
    code: String,
    name: String,
    exclusive: Option<roxmltree::NodeId>,
}

fn choices(field: Field, layout: &str) -> Result<Vec<Choice>, Box<dyn std::error::Error>> {
    let rules = std::env::var("XKB_DEFAULT_RULES")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "evdev".into());
    let file = format!("rules/{rules}.xml");
    let path = xkb::Context::new(xkb::CONTEXT_NO_FLAGS)
        .include_paths()
        .map(|root| root.join(&file))
        .find(|path| path.is_file())
        .ok_or_else(|| format!("Cannot find {file} in the XKB search path."))?;
    let xml = std::fs::read_to_string(path)?;
    let doc = Document::parse_with_options(
        &xml,
        ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )?;
    Ok(registry(&doc, field, layout))
}

fn item<'a>(node: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.has_tag_name("configItem"))?
        .children()
        .find(|n| n.has_tag_name(tag))?
        .text()
}

fn registry(doc: &Document<'_>, field: Field, layout: &str) -> Vec<Choice> {
    let tag = match field {
        Field::Layout => "layout",
        Field::Variant => "variant",
        Field::Model => "model",
        Field::Options => "option",
    };
    let mut entries = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name(tag)) {
        if field == Field::Variant
            && !node
                .ancestors()
                .any(|n| n.has_tag_name("layout") && item(n, "name") == Some(layout))
        {
            continue;
        }
        let Some(code) = item(node, "name") else {
            continue;
        };
        let mut name = item(node, "description").unwrap_or(code).to_owned();
        let mut exclusive = None;
        if let Some(group) = node.parent().filter(|p| p.has_tag_name("group")) {
            if let Some(category) = item(group, "description") {
                name = format!("{category} · {name}");
            }
            if group.attribute("allowMultipleSelection") == Some("false") {
                exclusive = Some(group.id());
            }
        }
        entries.push(Choice {
            code: code.into(),
            name,
            exclusive,
        });
    }
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    if field == Field::Variant {
        entries.insert(
            0,
            Choice {
                code: String::new(),
                name: "Layout default".into(),
                exclusive: None,
            },
        );
    }
    entries
}

fn toggle(options: &str, choice: &Choice, entries: &[Choice]) -> String {
    let mut codes: Vec<_> = options.split(',').filter(|s| !s.is_empty()).collect();
    if codes.contains(&choice.code.as_str()) {
        codes.retain(|&s| s != choice.code);
    } else {
        if let Some(group) = choice.exclusive {
            codes.retain(|&s| {
                !entries
                    .iter()
                    .any(|e| e.exclusive == Some(group) && e.code == s)
            });
        }
        codes.push(&choice.code);
    }
    codes.join(",")
}

pub(super) fn section(draft: Draft) -> Div {
    let mut list = div().flex().flex_col().gap(3_f32);
    for (field, title, hint) in [
        (Field::Layout, "Layout", "Key mapping, e.g. jp or us"),
        (
            Field::Variant,
            "Variant",
            "Leave empty for the layout default",
        ),
        (
            Field::Model,
            "Model",
            "Physical keyboard, e.g. jp106 or pc105",
        ),
        (
            Field::Options,
            "Options",
            "Select multiple options or enter comma-separated codes",
        ),
    ] {
        let open = signal(false);
        let input = entry(
            draft,
            None,
            move |p| field.value(&p.keyboard).to_owned(),
            move |value| {
                draft.change(|p| field.set(&mut p.keyboard, value.into()));
                Ok(())
            },
        );
        let restore = reset(
            draft,
            move |p, d| field.value(&p.keyboard) != field.value(&d.keyboard),
            move |p, d| field.set(&mut p.keyboard, field.value(&d.keyboard).into()),
        );
        let button = styled_button(
            "Choose",
            ButtonStyle::tonal().trailing_icon(icons::ARROW_DROP_DOWN),
        )
        .on_click(move |_| open.set(true));
        list = list.child(
            row()
                .flex_wrap()
                .flex_none()
                .gap(12_f32)
                .dyn_style(|s| s.bg(color_scheme().surface_container))
                .rounded(12_f32)
                .px(18_f32)
                .py(14_f32)
                .child(description(title, hint))
                .child(restore)
                .child(input.w(198.))
                .child(button)
                .child(dialog(
                    move || open.get(),
                    move || open.set(false),
                    move || picker(draft, field, title, open),
                )),
        );
    }
    list
}

fn picker(draft: Draft, field: Field, title: &'static str, open: Signal<bool>) -> Div {
    let multi = field == Field::Options;
    let header = row()
        .flex_none()
        .child(div().text_size(22_f32).child(title))
        .child(div().flex_1())
        .child(
            text_button(if multi { "Done" } else { "Cancel" }).on_click(move |_| open.set(false)),
        );
    let body = div()
        .w(524.)
        .p(22_f32)
        .flex()
        .flex_col()
        .gap(12_f32)
        .child(header);
    let layout = memo(move || draft.get().keyboard.layout.clone());
    body.child(dyn_view(move || {
        let layouts = layout.get();
        let slot = signal(0);
        let mut content = div().flex().flex_col().gap(12_f32);
        if matches!(field, Field::Layout | Field::Variant) && layouts.contains(',') {
            let mut tabs = row().gap(6_f32).flex_wrap();
            for (i, code) in layouts.split(',').enumerate() {
                tabs = tabs.child(
                    text_button(format!("{} · {code}", i + 1))
                        .dyn_style(move |s| {
                            if slot.get() == i {
                                s.bg(color_scheme().secondary_container)
                            } else {
                                s
                            }
                        })
                        .on_click(move |_| slot.set(i)),
                );
            }
            content = content.child(tabs);
        }
        content.child(dyn_view(move || options(draft, field, open, slot.get())))
    }))
}

fn options(draft: Draft, field: Field, open: Signal<bool>, index: usize) -> Div {
    let current = draft
        .values
        .get_untracked()
        .expect("loaded keyboard settings");
    let layout = current
        .keyboard
        .layout
        .split(',')
        .nth(index)
        .expect("selected layout");
    let selected = move |k: &KeyboardConfig, code: &str| {
        let mut values = field.value(k).split(',');
        if field == Field::Options {
            values.any(|v| v == code)
        } else {
            values.nth(index).unwrap_or("") == code
        }
    };
    let mut entries = match choices(field, layout) {
        Ok(items) => items,
        Err(e) => {
            return div().child(format!(
                "Cannot load XKB choices. {e} Enter the code directly."
            ));
        }
    };
    entries.sort_by_key(|e| !selected(&current.keyboard, &e.code));
    let entries = signal(Rc::new(entries));
    let search = signal(String::new());
    let matches = memo(move || {
        let query = search.get().to_lowercase();
        let mut hits = entries
            .get()
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                (e.code.to_lowercase().contains(&query) || e.name.to_lowercase().contains(&query))
                    .then_some(i)
            })
            .collect::<Vec<_>>();
        if !query.is_empty() {
            entries
                .with(|items| hits.sort_by_key(|&i| !items[i].code.eq_ignore_ascii_case(&query)));
        }
        hits
    });
    let choose = move |i: usize| {
        let entries = entries.get_untracked();
        let choice = &entries[i];
        draft.change(|p| field.select(&mut p.keyboard, index, choice, &entries));
        if field != Field::Options {
            open.set(false);
        }
    };
    let cursor = signal(0_usize);
    effect(move || {
        search.get();
        cursor.set(0);
    });
    let input = outlined_text_field(
        search,
        TextFieldStyle::new()
            .leading(sized_icon(icons::SEARCH, 20.))
            .label("Search by name or code")
            .on_submit(move |_| {
                if let Some(&i) = matches.get().get(cursor.get()) {
                    choose(i)
                }
            }),
    )
    .w_full()
    .on_key_down(move |event| {
        let index = cursor.get();
        let next = match event.key {
            Key::Named(NamedKey::ArrowDown) => {
                (index + 1).min(matches.with(|m| m.len().saturating_sub(1)))
            }
            Key::Named(NamedKey::ArrowUp) => index.saturating_sub(1),
            _ => return,
        };
        event.prevent_default();
        cursor.set(next);
    })
    .into_view();
    let editor = field_editor(input);
    // The modal takes focus as it mounts. Allow typing immediately after it opens.
    request_frame(move |_| {
        if open.is_alive() && open.get_untracked() {
            with_doc(|doc| doc.pending_focus = Some(Some(editor)));
        }
    });
    let results = dyn_view(move || {
        let items = entries.get();
        let hits = matches.get();
        let mut list = div()
            .flex()
            .flex_col()
            .gap(3_f32)
            .h(328.)
            .overflow_y_scroll();
        if hits.is_empty() {
            return list.child("No matching XKB entries");
        }
        let mut rows = Vec::with_capacity(hits.len());
        for (index, i) in hits.into_iter().enumerate() {
            let target = node_ref();
            rows.push(target);
            let e = &items[i];
            let code = e.code.clone();
            let checked = memo(move || selected(&draft.get().keyboard, &code));
            list = list.child(
                row()
                    .node_ref(target)
                    .flex_none()
                    .focusable()
                    .cursor(CursorIcon::Pointer)
                    .gap(12_f32)
                    .px(12_f32)
                    .py(10_f32)
                    .min_h(44.)
                    .rounded(10_f32)
                    .sheet(move || {
                        let c = color_scheme();
                        let bg = if checked.get() {
                            c.secondary_container
                        } else {
                            c.surface_container
                        };
                        let focus = |s: Style| s.border(1_f32).border_color(c.primary);
                        Rc::new(
                            Sheet::new(|s| {
                                let s = s.bg(bg);
                                if cursor.get() == index { focus(s) } else { s }
                            })
                            .hover(|s| s.bg(c.surface.mix(c.primary, 0.23)))
                            .focus(focus),
                        )
                    })
                    .child(
                        div()
                            .w(14.)
                            .dyn_style(|s| s.text_color(color_scheme().primary))
                            .child(text(move || if checked.get() { "✓" } else { "" })),
                    )
                    .child(div().flex_1().child(e.name.clone()))
                    .child(
                        div()
                            .max_w(170.)
                            .text_size(13_f32)
                            .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                            .child(e.code.clone()),
                    )
                    .on_click(move |_| choose(i)),
            );
        }
        effect(move || {
            if let Some(row) = rows.get(cursor.get()) {
                row.scroll_into_view()
            }
        });
        list
    });
    div()
        .flex()
        .flex_col()
        .gap(12_f32)
        .child(input)
        .child(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_one_layout_preserves_the_other_variant_in_its_slot() {
        let mut k = KeyboardConfig {
            layout: "us,jp".into(),
            variant: "dvorak,kana".into(),
            ..Default::default()
        };
        Field::Layout.set(&mut k, "de,jp".into());
        assert_eq!(k.variant, ",kana");
        Field::Layout.set(&mut k, "de".into());
        assert_eq!(k.variant, "");
    }

    #[test]
    fn exclusive_options_only_replace_members_of_their_own_group() {
        let doc = Document::parse(
            r#"<group allowMultipleSelection="false">
            <option><configItem><name>caps:a</name></configItem></option>
            <option><configItem><name>caps:b</name></configItem></option>
        </group>"#,
        )
        .expect("XKB registry");
        let entries = registry(&doc, Field::Options, "");
        let selected = toggle("caps:a,custom:keep", &entries[1], &entries);
        assert_eq!(selected, "custom:keep,caps:b");
        assert_eq!(toggle(&selected, &entries[1], &entries), "custom:keep");
    }
}
