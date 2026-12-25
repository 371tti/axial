use super::*;
use palette::{FromColor, Hsl, Hsv, Oklch, Srgb, convert::FromColorUnclamped};

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Accent,
    Unfocused,
}

impl Target {
    fn get(self, p: &Preferences) -> Option<[f64; 3]> {
        match self {
            Self::Accent => p.accent,
            Self::Unfocused => p.unfocused_border_color,
        }
    }

    fn set(self, p: &mut Preferences, color: Option<[f64; 3]>) {
        match self {
            Self::Accent => p.accent = color,
            Self::Unfocused => p.unfocused_border_color = color,
        }
    }

    fn default_rgb(self) -> [f64; 3] {
        match self {
            Self::Accent => Palette::default().accent,
            Self::Unfocused => axial_config::DEFAULT_UNFOCUSED_BORDER_COLOR,
        }
    }

    fn rgb(self, p: &Preferences) -> [f64; 3] {
        self.get(p).unwrap_or_else(|| self.default_rgb())
    }
}

fn hex(rgb: [f64; 3]) -> String {
    let [r, g, b] = rgb.map(|n| (n * 255.).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn parse_hex(text: &str) -> Result<[f64; 3], String> {
    let s = text.strip_prefix('#').unwrap_or(text);
    if !matches!(s.len(), 3 | 6) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Use #RGB or #RRGGBB.".into());
    }
    let n = u32::from_str_radix(s, 16).expect("validated hex color");
    let bits = if s.len() == 3 { 4 } else { 8 };
    let mask = (1 << bits) - 1;
    Ok([2, 1, 0].map(|i| f64::from((n >> (bits * i)) & mask) / f64::from(mask)))
}

pub(super) fn colors(draft: Draft) -> Div {
    let relative = memo(move || draft.get().theme == Theme::Relative);
    let selected = signal(Target::Accent);
    let hidden = memo(move || draft.get().unfocused_border_color.is_none());
    let modes = group(
        &["Fixed", "Desktop"],
        move |i| relative.get() == (i == 1),
        move |i| {
            draft.change(|p| {
                p.theme = if i == 1 {
                    Theme::Relative
                } else {
                    Theme::Fixed
                }
            })
        },
    );
    let theme = row()
        .gap(10_f32)
        .flex_wrap()
        .child(
            div()
                .flex_1()
                .min_w(210.)
                .flex()
                .flex_col()
                .child(row().gap(4_f32).child("Color scheme").child(reset(
                    draft,
                    |p, d| p.theme != d.theme,
                    |p, d| p.theme = d.theme,
                )))
                .child(
                    div()
                        .text_size(13_f32)
                        .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
                        .child("Pick an accent or follow the desktop theme"),
                ),
        )
        .child(modes);
    div()
        .flex()
        .flex_col()
        .gap(12_f32)
        .child(card().child(slider(
            draft,
            "Corner radius",
            Scale::Radius,
            |p| f64::from(p.window_corner_radius),
            |p, n| p.window_corner_radius = n as u8,
        )))
        .child(card().child(theme).child(dyn_view(move || {
            if relative.get() {
                return div().hidden();
            }
            let targets = [Target::Accent, Target::Unfocused];
            group(
                &["Accent", "Unfocused border"],
                move |i| selected.get() == targets[i],
                move |i| selected.set(targets[i]),
            )
        })))
        .child(dyn_view(move || {
            let target = if relative.get() {
                Target::Unfocused
            } else {
                selected.get()
            };
            if target == Target::Unfocused && hidden.get() {
                return card().child(
                    row()
                        .child(div().flex_1().child("Unfocused border hidden"))
                        .child(text_button("Show border").on_click(move |_| {
                            draft.change(|p| target.set(p, Some(target.default_rgb())))
                        })),
                );
            }
            picker(draft, target)
        }))
}

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Rgb,
    Hex,
    Hsv,
    Hsl,
    Oklch,
}

impl Format {
    fn channels(self) -> [(&'static str, f64); 3] {
        match self {
            Self::Rgb | Self::Hex => [("R", 255.), ("G", 255.), ("B", 255.)],
            Self::Hsv => [("H°", 360.), ("S%", 100.), ("V%", 100.)],
            Self::Hsl => [("H°", 360.), ("S%", 100.), ("L%", 100.)],
            Self::Oklch => [("L", 1.), ("C", 0.4), ("H°", 360.)],
        }
    }

    fn components(self, [r, g, b]: [f64; 3]) -> [f64; 3] {
        let rgb = Srgb::new(r, g, b);
        match self {
            Self::Rgb | Self::Hex => [r, g, b].map(|v| v * 255.),
            Self::Hsv => {
                let (h, s, v) = Hsv::from_color(rgb).into_components();
                [h.into_positive_degrees(), s * 100., v * 100.]
            }
            Self::Hsl => {
                let (h, s, l) = Hsl::from_color(rgb).into_components();
                [h.into_positive_degrees(), s * 100., l * 100.]
            }
            Self::Oklch => {
                let (l, c, h) = Oklch::from_color(rgb).into_components();
                [l, c, h.into_positive_degrees()]
            }
        }
    }

    fn rgb(self, [a, b, c]: [f64; 3]) -> [f64; 3] {
        let rgb: Srgb<f64> = match self {
            Self::Rgb | Self::Hex => return [a, b, c].map(|n| n / 255.),
            Self::Hsv => Srgb::from_color(Hsv::new(a, b / 100., c / 100.)),
            Self::Hsl => Srgb::from_color(Hsl::new(a, b / 100., c / 100.)),
            Self::Oklch => Srgb::from_color_unclamped(Oklch::new(a, b, c)),
        };
        [rgb.red, rgb.green, rgb.blue]
    }

    fn display(self, v: f64) -> String {
        let k = match self {
            Self::Oklch => 100000.,
            Self::Rgb | Self::Hex => 1.,
            _ => 100.,
        };
        ((v * k).round() / k).to_string()
    }
}

fn clip(rgb: [f64; 3]) -> [f64; 3] {
    rgb.map(|x| x.clamp(0., 1.))
}

// sRGB is the stored value. Keep the active coordinates while editing: black
// loses hue and saturation, and an OKLCH color can extend beyond sRGB.
#[derive(Clone, Copy)]
struct Picker {
    draft: Draft,
    target: Target,
    edit: Signal<Option<(Format, [f64; 3])>>,
}

impl Picker {
    fn read(self, format: Format) -> [f64; 3] {
        let rgb = self.target.rgb(&self.draft.get());
        if let Some((source, coords)) = self.edit.get()
            && clip(source.rgb(coords)) == rgb
        {
            if source == format {
                return coords;
            }
            if matches!(
                (source, format),
                (Format::Hsl, Format::Hsv) | (Format::Hsv, Format::Hsl)
            ) {
                let mut converted = format.components(rgb);
                converted[0] = coords[0];
                return converted;
            }
        }
        format.components(rgb)
    }

    fn set(self, format: Format, coords: [f64; 3]) {
        batch(|| {
            self.edit.set(Some((format, coords)));
            self.draft
                .change(|p| self.target.set(p, Some(clip(format.rgb(coords)))));
        });
    }

    fn adjust(self, format: Format, axis: usize, value: f64) {
        let mut coords = self.read(format);
        coords[axis] = value;
        self.set(format, coords);
    }
}

fn picker(draft: Draft, target: Target) -> Div {
    use Format::*;
    let picker = Picker {
        draft,
        target,
        edit: signal(None),
    };
    let original = target.get(&draft.values.get_untracked().expect("loaded settings"));
    let format = signal(Rgb);
    let switch = group(
        &["RGB", "HEX", "HSV", "HSL", "OKLCH"],
        move |i| format.get() == [Rgb, Hex, Hsv, Hsl, Oklch][i],
        move |i| format.set([Rgb, Hex, Hsv, Hsl, Oklch][i]),
    );
    let sample = row()
        .rounded(20_f32)
        .overflow_clip()
        .child(
            div()
                .size(34.)
                .bg(paint(original.unwrap_or_else(|| target.default_rgb())))
                .cursor(CursorIcon::Pointer)
                .on_click(move |_| draft.change(|p| target.set(p, original))),
        )
        .child(
            div()
                .size(34.)
                .dyn_style(move |s| s.bg(paint(target.rgb(&draft.get())))),
        );
    let heading = row()
        .flex_wrap()
        .gap(8_f32)
        .child(match target {
            Target::Accent => "Accent color",
            Target::Unfocused => "Unfocused border",
        })
        .child(reset(
            draft,
            move |p, d| target.get(p) != target.get(d),
            move |p, d| target.set(p, target.get(d)),
        ))
        .children((target == Target::Unfocused).then(|| {
            text_button("Hide border").on_click(move |_| draft.change(|p| target.set(p, None)))
        }))
        .child(div().flex_1())
        .child(
            text(move || hex(target.rgb(&draft.get())))
                .dyn_style(|s| s.text_color(color_scheme().on_surface_variant)),
        )
        .child(sample)
        .child(text_button("Copy HEX").on_click(move |_| {
            set_clipboard(ClipboardKind::Clipboard, hex(target.rgb(&draft.get())))
        }));
    let controls = dyn_view(move || {
        let mode = format.get();
        let mut list = div().flex().flex_col().gap(10_f32);
        if mode == Hex {
            let field = entry(
                draft,
                None,
                move |p| hex(target.rgb(p)),
                move |text| {
                    let rgb = parse_hex(text)?;
                    draft.change(|p| target.set(p, Some(rgb)));
                    Ok(())
                },
            )
            .w_full();
            return list
                .child(description("Hex color", "Use #RGB or #RRGGBB"))
                .child(field);
        }
        for (i, (label, max)) in mode.channels().into_iter().enumerate() {
            let input = entry(
                draft,
                None,
                move |_| mode.display(picker.read(mode)[i]),
                move |text| {
                    let value = text
                        .parse::<f64>()
                        .map_err(|_| format!("{label} needs a number."))?;
                    if !(0.0..=max).contains(&value) || (mode == Rgb && value.fract() != 0.) {
                        return Err(format!("Use {label} from 0 to {max}."));
                    }
                    picker.adjust(mode, i, value);
                    Ok(())
                },
            );
            list = list.child(
                row()
                    .gap(12_f32)
                    .child(div().w(24.).child(label))
                    .child(track(picker, mode, i, false))
                    .child(input),
            );
        }
        if mode == Oklch {
            list = list.child(
                text(move || {
                    if mode
                        .rgb(picker.read(mode))
                        .iter()
                        .any(|x| !(-0.000001..=1.000001).contains(x))
                    {
                        "Outside sRGB · saved color is clipped"
                    } else {
                        ""
                    }
                })
                .dyn_style(|s| s.text_color(color_scheme().tertiary))
                .text_size(12_f32),
            );
        }
        list
    });
    let mut swatches = row().gap(10_f32).flex_wrap();
    for color in [
        target.default_rgb(),
        [0.48, 0.65, 1.],
        [0.75, 0.62, 1.],
        [1., 0.58, 0.68],
        [1., 0.74, 0.45],
        [1., 0.86, 0.51],
        [0.41, 0.87, 0.66],
        [0.79, 0.84, 0.90],
    ] {
        let value = if color == target.default_rgb() {
            target.get(&draft.defaults.get_untracked())
        } else {
            Some(color)
        };
        swatches = swatches.child(
            row()
                .size(30.)
                .rounded(15_f32)
                .justify_center()
                .bg(paint(color))
                .text_color(foreground(paint(color)))
                .cursor(CursorIcon::Pointer)
                .child(text(move || {
                    if hex(target.rgb(&draft.get())) == hex(color) {
                        "✓"
                    } else {
                        ""
                    }
                }))
                .on_click(move |_| draft.change(|p| target.set(p, value))),
        );
    }
    let palette = div()
        .flex()
        .flex_col()
        .gap(6_f32)
        .flex_1()
        .min_w(228.)
        .max_w(300.)
        .child(spectrum(picker))
        .child(track(picker, Hsv, 0, true));
    let detail = div()
        .flex()
        .flex_col()
        .gap(16_f32)
        .min_w(296.)
        .flex_1()
        .child(switch)
        .child(controls);
    card()
        .child(heading)
        .child(row().gap(24_f32).flex_wrap().child(palette).child(detail))
        .child(swatches)
}

fn track(picker: Picker, mode: Format, i: usize, hue_bar: bool) -> Div {
    let max = mode.channels()[i].1;
    let gradient = move || {
        let mut coords = if hue_bar {
            [0., 100., 100.]
        } else {
            picker.read(mode)
        };
        let mut gradient = Gradient::linear(0., 0., 1., 0.);
        for n in 0..=24 {
            let t = f64::from(n) / 24.;
            coords[i] = max * t;
            gradient = gradient.stop(t as f32, paint(clip(mode.rgb(coords))));
        }
        gradient
    };
    let width = signal(0.);
    let background = svg()
        .view_box(0., 0., 100., 12.)
        .aspect(svg::SvgAspect {
            align: None,
            slice: false,
        })
        .size_full()
        .child(svg::rect(0., 0., 100., 12.).dyn_style(move |s| s.fill(gradient())));
    row()
        .relative()
        .flex_1()
        .min_w(96.)
        .h(30.)
        .cursor(CursorIcon::Pointer)
        .on_resized(move |w, _| width.set_if_changed(w))
        .child(
            div()
                .w_full()
                .h(13.)
                .rounded(8_f32)
                .overflow_clip()
                .child(background),
        )
        .child(
            div()
                .absolute()
                .size(8.)
                .h(28.)
                .rounded(4_f32)
                .bg(rgb(0xffffff))
                .border(2_f32)
                .border_color(rgb(0x18181b))
                .dyn_style(move |s| s.left((picker.read(mode)[i] / max) as f32 * width.get() - 4.)),
        )
        .grab_threshold(0.)
        .on_grab(move |g| {
            if matches!(g.phase, GrabPhase::Start | GrabPhase::Move) {
                let n = (f64::from(g.local.x) / f64::from(g.rect.width)).clamp(0., 1.) * max;
                picker.adjust(mode, i, if mode == Format::Rgb { n.round() } else { n });
            }
        })
}

fn spectrum(picker: Picker) -> Div {
    let marker = move || {
        let [_, s, v] = picker.read(Format::Hsv);
        format!(
            "M{} {}a7 7 0 1 0 14 0a7 7 0 1 0 -14 0",
            s * 3. - 7.,
            (100. - v) * 1.6
        )
    };
    let black = Gradient::linear(0., 0., 0., 1.)
        .stop(0., rgb(0).with_alpha(0.))
        .stop(1., rgb(0));
    let square = svg()
        .view_box(0., 0., 300., 160.)
        .size_full()
        .child(svg::rect(0., 0., 300., 160.).dyn_style(move |style| {
            let [h, _, _] = picker.read(Format::Hsv);
            style.fill(
                Gradient::linear(0., 0., 1., 0.)
                    .stop(0., rgb(0xffffff))
                    .stop(1., paint(Format::Hsv.rgb([h, 100., 100.]))),
            )
        }))
        .child(svg::rect(0., 0., 300., 160.).fill(black))
        .child(
            svg::path(marker)
                .fill_none()
                .stroke(rgb(0x151515))
                .stroke_width(4_f32),
        )
        .child(
            svg::path(marker)
                .fill_none()
                .stroke(rgb(0xffffff))
                .stroke_width(2_f32),
        );
    div()
        .w_full()
        .aspect_ratio(300. / 160.)
        .rounded(10_f32)
        .overflow_clip()
        .child(square)
        .grab_threshold(0.)
        .on_grab(move |g| {
            if matches!(g.phase, GrabPhase::Start | GrabPhase::Move) {
                let s = (f64::from(g.local.x) / f64::from(g.rect.width)).clamp(0., 1.);
                let v = 1. - (f64::from(g.local.y) / f64::from(g.rect.height)).clamp(0., 1.);
                picker.set(
                    Format::Hsv,
                    [picker.read(Format::Hsv)[0], s * 100., v * 100.],
                );
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converting_the_picker_preserves_the_saved_srgb_color() {
        for rgb in [[0., 0., 0.], [1., 1., 1.], [0.37, 0.78, 0.92], [1., 0., 0.]] {
            for mode in [Format::Rgb, Format::Hsv, Format::Hsl, Format::Oklch] {
                assert_eq!(hex(mode.rgb(mode.components(rgb))), hex(rgb));
            }
        }
        let wide = Format::Oklch.rgb([0.65, 0.38, 155.]);
        assert_ne!(clip(wide), wide);
    }

    #[test]
    fn hex_edit_preserves_rgb_channel_order_and_rejects_alpha() {
        assert_eq!(hex(parse_hex("#2Af").expect("short color")), "#22AAFF");
        assert_eq!(hex(parse_hex("19b38e").expect("six digits")), "#19B38E");
        for input in ["#abcd", "#00000000", "FFF🦀", "+12345"] {
            assert!(parse_hex(input).is_err());
        }
    }
}
