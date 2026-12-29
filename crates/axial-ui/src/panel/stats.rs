use super::{Details, Panel, row};
use anti_webui::prelude::*;
use anti_webui_md3e::{color_scheme, components::sized_icon, icons};
use axial_management::ViewportStats;

impl Panel {
    pub(super) fn stats(self, width: f32, available: f32) -> Div {
        // Only replace the numbers and cards. Keep the scroll container mounted.
        div()
            .flex()
            .flex_col()
            .max_h(available)
            .overflow_y_scroll()
            .px(10_f32)
            .pb(10_f32)
            .child(dyn_view(move || match self.info.get() {
                Some(Details::Stats(data)) => content(&data, width),
                _ => div(),
            }))
    }
}

fn content(stats: &ViewportStats, width: f32) -> Div {
    let c = color_scheme();
    let sample = stats.sample.as_ref();
    let frame = sample.and_then(|s| s.timing.as_ref());
    let label = |s: &'static str| text(s).text_size(13_f32).text_color(c.on_surface_variant);
    let value = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    let ms = |v: Option<f64>| value(v.map(|n| format!("{n:.3} ms")));
    let bytes = |n: u64| {
        if n >= 1 << 20 {
            format!("{:.1} MiB", n as f64 / 1048576.)
        } else if n >= 1024 {
            format!("{:.1} KiB", n as f64 / 1024.)
        } else {
            format!("{n} B")
        }
    };
    let card = || {
        div()
            .flex()
            .flex_col()
            .min_w(0.)
            .gap(9_f32)
            .p(15_f32)
            .rounded(18_f32)
            .bg(c.surface_container_high)
    };
    let field = |title, v: String| {
        row()
            .gap(6_f32)
            .justify_between()
            .child(label(title))
            .child(v)
    };
    let metric = |title, v: String| {
        div()
            .flex_1()
            .min_w(0.)
            .flex()
            .flex_col()
            .gap(4_f32)
            .child(label(title))
            .child(text(v).text_size(if width >= 600. { 21_f32 } else { 16_f32 }))
    };
    let pair = |left: Div, right: Div| {
        let group = div().flex().flex_none().gap(8_f32);
        if width >= 520. {
            group.flex_row().child(left.flex_1()).child(right.flex_1())
        } else {
            group.flex_col().child(left).child(right)
        }
    };
    let [w, h] = stats.size;
    let hz = stats
        .refresh_millihz
        .map(|r| format!("  ·  {:.2} Hz", r as f64 / 1000.))
        .unwrap_or_default();
    let status = match sample {
        None => "Sampling…".into(),
        Some(s) if s.frames == 0 => "Idle".into(),
        Some(s) => format!("{} frames  ·  {:.2} s", s.frames, s.seconds),
    };
    let header = row()
        .gap(12_f32)
        .child(sized_icon(icons::BAR_CHART, 24.).text_color(c.primary))
        .child(
            div()
                .flex_1()
                .min_w(0.)
                .flex()
                .flex_col()
                .gap(3_f32)
                .overflow_clip()
                .whitespace_nowrap()
                .child(text(format!("{}  ·  #{}", stats.name, stats.viewport)).text_size(18_f32))
                .child(
                    text(format!("{w} × {h}{hz}"))
                        .text_size(13_f32)
                        .text_color(c.on_surface_variant),
                ),
        )
        .child(text(status).text_size(13_f32).text_color(c.primary));
    let summary = card()
        .flex_none()
        .gap(14_f32)
        .child(header)
        .child(div().h(1.).bg(c.outline_variant))
        .child(pair(
            row()
                .child(metric(
                    "FPS",
                    value(sample.map(|s| format!("{:.1}", s.frames as f64 / s.seconds))),
                ))
                .child(metric(
                    "Redrawn",
                    value(frame.map(|f| format!("{:.1}%", f.redraw_percent))),
                )),
            row()
                .child(metric("GPU mean", ms(frame.and_then(|f| f.gpu_ms))))
                .child(metric("GPU p95", ms(frame.and_then(|f| f.gpu_p95_ms)))),
        ));
    let host = card()
        .child(text("Host time per frame").text_color(c.primary))
        .child(field("Layout", ms(frame.map(|f| f.layout_ms))))
        .child(field("Draw list", ms(frame.map(|f| f.list_ms))))
        .child(field("Record", ms(frame.map(|f| f.record_ms))))
        .child(field("Queue submit", ms(frame.map(|f| f.submit_ms))));
    let work = card()
        .child(text("Sample workload").text_color(c.primary))
        .child(field(
            "Draw calls / frame",
            value(frame.map(|f| format!("{:.1}", f.draw_calls))),
        ))
        .child(field(
            "Commands reused",
            value(frame.map(|f| f.replayed.to_string())),
        ))
        .child(field(
            "Uploaded",
            value(frame.map(|f| bytes(f.upload_bytes))),
        ))
        .child(field("Copied", value(frame.map(|f| bytes(f.copy_bytes)))));
    let totals_row = |a: Div, b: Div| {
        if width >= 520. {
            row().gap(32_f32).child(a.flex_1()).child(b.flex_1())
        } else {
            div().flex().flex_col().gap(8_f32).child(a).child(b)
        }
    };
    let mut totals = card()
        .flex_none()
        .child(text("Viewport totals").text_color(c.primary))
        .child(totals_row(
            field("Submitted", stats.submitted.to_string()),
            field("Completed", stats.completed.to_string()),
        ))
        .child(totals_row(
            field("Presented", value(stats.presented.map(|n| n.to_string()))),
            field("Discarded", stats.discarded.to_string()),
        ));
    if stats.presented.is_some() {
        totals = totals.child(totals_row(
            field("Last flip interval", ms(stats.last_flip_ms)),
            field("Submit to flip", ms(stats.last_latency_ms)),
        ));
    }
    let reasons = frame
        .filter(|f| !f.reasons.is_empty())
        .map(|f| f.reasons.join("  ·  ").to_lowercase());
    div()
        .flex()
        .flex_col()
        .flex_none()
        .text_size(14_f32)
        .gap(8_f32)
        .child(summary)
        .child(pair(host, work))
        .child(totals)
        .child(
            row()
                .px(10_f32)
                .gap(12_f32)
                .child(label("Redraw"))
                .child(div().flex_1().min_w(0.).child(value(reasons))),
        )
}
