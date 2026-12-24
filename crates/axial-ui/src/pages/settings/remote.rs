use super::*;
use anti_webui_md3e::components::switch;
use std::net::{IpAddr, Ipv4Addr};

pub(super) fn section(draft: Draft) -> Div {
    let capture = memo(move || draft.get().capture);
    let serving = memo(move || draft.get().rd_server.is_some());
    let seats = [0, 1, 2, 4, 8];
    let capacity = row()
        .gap(12_f32)
        .flex_wrap()
        .child(description(
            "Spare seats",
            "One per interactive RD or MCP session.",
        ))
        .child(reset(
            draft,
            |p, d| p.preallocated_seats != d.preallocated_seats,
            |p, d| p.preallocated_seats = d.preallocated_seats,
        ))
        .child(group(
            &seats.map(|n| n.to_string()),
            move |i| draft.get().preallocated_seats == seats[i],
            move |i| draft.change(|p| p.preallocated_seats = seats[i]),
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
    let startup = card()
        .child(row().child(restart_badge()))
        .child(dyn_view(move || {
            if serving.get() {
                return row().child(description(
                    "Screen capture is on",
                    "Turn off remote desktop first to disable capture.",
                ));
            }
            toggle(
                draft,
                "Screen capture",
                "Allow screen sharing, remote desktop and MCP.",
                |p| p.capture,
                |p, on| p.capture = on,
            )
        }))
        .child(capacity);
    div()
        .flex()
        .flex_col()
        .gap(14_f32)
        .child(startup)
        .child(dyn_view(move || {
            if !capture.get() {
                return card().child(description(
                    "Capture disabled",
                    "Enable screen capture and restart Axial to use remote desktop and MCP.",
                ));
            }
            div()
                .flex()
                .flex_col()
                .gap(14_f32)
                .child(caption("Session services"))
                .child(rd(draft))
                .child(mcp(draft))
        }))
}

fn mcp(draft: Draft) -> Div {
    let enabled = memo(move || draft.get().mcp);
    card()
        .child(toggle(
            draft,
            "Axial MCP",
            "Turning off access closes active MCP views and releases their seats.",
            |p| p.mcp,
            |p, on| p.mcp = on,
        ))
        .child(dyn_view(move || {
            if !enabled.get() {
                return div().hidden();
            }
            let idle = entry(
                draft,
                None,
                |p| p.mcp_defaults.idle_timeout_secs.to_string(),
                move |s| {
                    let secs = s
                        .parse::<u32>()
                        .ok()
                        .filter(|&n| n > 0)
                        .ok_or("Enter at least 1 second.")?;
                    draft.change(|p| p.mcp_defaults.idle_timeout_secs = secs);
                    Ok(())
                },
            );
            let times = [60, 300, 600];
            div()
                .flex()
                .flex_col()
                .gap(16_f32)
                .child(
                    row()
                        .gap(12_f32)
                        .flex_wrap()
                        .child(badge("Applies when axial-mcp restarts"))
                        .child(caption("Host arguments override these defaults.")),
                )
                .child(slider(
                    draft,
                    "Pointer move",
                    Scale::Cursor,
                    |p| p.mcp_defaults.cursor_duration_ms.into(),
                    |p, v| p.mcp_defaults.cursor_duration_ms = v as u16,
                ))
                .child(
                    row()
                        .gap(10_f32)
                        .flex_wrap()
                        .child(description(
                            "Idle timeout",
                            "Release the seat and views between tool calls.",
                        ))
                        .child(reset(
                            draft,
                            |p, d| {
                                p.mcp_defaults.idle_timeout_secs != d.mcp_defaults.idle_timeout_secs
                            },
                            |p, d| {
                                p.mcp_defaults.idle_timeout_secs = d.mcp_defaults.idle_timeout_secs
                            },
                        ))
                        .child(group(
                            &["1 min", "5 min", "10 min"],
                            move |i| draft.get().mcp_defaults.idle_timeout_secs == times[i],
                            move |i| draft.change(|p| p.mcp_defaults.idle_timeout_secs = times[i]),
                        ))
                        .child(idle)
                        .child("s"),
                )
        }))
}

fn rd(draft: Draft) -> Div {
    let enabled = memo(move || draft.get().rd_server.is_some());
    let address = signal(IpAddr::V4(Ipv4Addr::LOCALHOST));
    effect(move || {
        if let Some(ip) = draft.get().rd_server {
            address.set_if_changed(ip);
        }
    });
    let toggle = switch(Binding::new(
        move || enabled.get(),
        move |on: bool| draft.change(|p| p.rd_server = on.then(|| address.get_untracked())),
    ));
    card()
        .child(
            row()
                .gap(16_f32)
                .child(description(
                    "Remote desktop",
                    "Turning off the server or changing its address disconnects clients.",
                ))
                .child(reset(
                    draft,
                    |p, d| p.rd_server != d.rd_server,
                    |p, d| p.rd_server = d.rd_server,
                ))
                .child(toggle),
        )
        .child(dyn_view(move || {
            if !enabled.get() {
                return div().text_size(13_f32).child(text(move || {
                    format!(
                        "Starts on {}. Set a password first with axial-rd-server passwd USER.",
                        address.get()
                    )
                }));
            }
            let input = entry(
                draft,
                Some("127.0.0.1"),
                |p| p.rd_server.map(|ip| ip.to_string()).unwrap_or_default(),
                move |value| {
                    let ip = value
                        .parse()
                        .map_err(|_| "Enter a valid IPv4 or IPv6 address.".to_string())?;
                    draft.change(|p| p.rd_server = Some(ip));
                    Ok(())
                },
            );
            row()
                .flex_wrap()
                .gap(14_f32)
                .child(description(
                    "Listen address",
                    "127.0.0.1 is local only. 0.0.0.0 listens on all IPv4 interfaces.",
                ))
                .child(input.w(240.))
        }))
}
