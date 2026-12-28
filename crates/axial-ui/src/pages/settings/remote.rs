use super::*;
use std::net::{IpAddr, Ipv4Addr};

pub(super) fn section(draft: Draft) -> Div {
    let capture = memo(move || draft.get().capture);
    let serving = memo(move || draft.get().rd_server.is_some());
    let mcp = memo(move || draft.get().mcp);
    let session = preview::inspect(draft);
    let startup = startup_section(
        "Screen sharing",
        card().child(dyn_view(move || {
            if serving.get() {
                return row().child(description(
                    "Screen capture is on",
                    "Turn off remote desktop first to disable capture.",
                ));
            }
            toggle(
                draft,
                "Screen capture",
                if capture.get() {
                    "Allow sharing, remote desktop and Axial MCP."
                } else {
                    "Enable capture and restart Axial to use remote desktop and Axial MCP."
                },
                |p| p.capture,
                |p, on| p.capture = on,
            )
        })),
    );
    column(24.).child(startup).child(dyn_view(move || {
        if !capture.get() {
            return div().hidden();
        }
        column(24.)
            .child(dyn_view(move || {
                let services = rows()
                    .child(rd(draft, serving))
                    .child(card().rounded(5_f32).child(toggle(
                        draft,
                        "Axial MCP",
                        "Turning off access closes active MCP views and releases their seats.",
                        |p| p.mcp,
                        |p, on| p.mcp = on,
                    )));
                match session.get() {
                    Some(Ok(Some(active))) if !active.capture => {
                        startup_section("Session services", services)
                    }
                    Some(Ok(Some(_))) => super::section("Session services", services),
                    _ => super::section(
                        "Session services",
                        services.child(
                            caption("These services need screen capture enabled at startup.")
                                .px(INSET),
                        ),
                    ),
                }
            }))
            .child(dyn_view(move || {
                if mcp.get() {
                    mcp_defaults(draft)
                } else {
                    div().hidden()
                }
            }))
    }))
}

fn mcp_defaults(draft: Draft) -> Div {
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
    let presets = group(
        [(60, "1 min"), (300, "5 min"), (600, "10 min")],
        move |seconds| draft.get().mcp_defaults.idle_timeout_secs == seconds,
        move |seconds| draft.change(|p| p.mcp_defaults.idle_timeout_secs = seconds),
    );
    let timeout = wrap(16.)
        .child(value_label(
            "Idle timeout (s)",
            reset(
                draft,
                |p, d| p.mcp_defaults.idle_timeout_secs != d.mcp_defaults.idle_timeout_secs,
                |p, d| p.mcp_defaults.idle_timeout_secs = d.mcp_defaults.idle_timeout_secs,
            ),
        ))
        .child(
            row()
                .flex_1()
                .min_w(296.)
                .gap(16_f32)
                .child(presets.flex_1())
                .child(idle),
        );
    column(12.)
        .child(
            wrap(16.)
                .pr(INSET)
                .justify_end()
                .child(heading("MCP defaults").flex_1().min_w(176.))
                .child(badge("Applies when axial-mcp restarts")),
        )
        .child(
            card()
                .child(caption("Host arguments override these defaults."))
                .child(slider(
                    draft,
                    "Pointer move",
                    Scale::Cursor,
                    |p| p.mcp_defaults.cursor_duration_ms.into(),
                    |p, v| p.mcp_defaults.cursor_duration_ms = v as u16,
                ))
                .child(column(6.).child(timeout).child(caption(
                    "When the timeout expires, MCP releases the seat and closes its views.",
                )))
                .child(caption(
                    "To test the IME over MCP, use the key action. The text action inserts text directly.",
                )),
        )
}

fn rd(draft: Draft, enabled: Memo<bool>) -> Div {
    let address = signal(IpAddr::V4(Ipv4Addr::LOCALHOST));
    effect(move || {
        if let Some(ip) = draft.get().rd_server {
            address.set_if_changed(ip);
        }
    });
    let toggle = settings_switch(Binding::new(
        move || enabled.get(),
        move |on: bool| draft.change(|p| p.rd_server = on.then(|| address.get_untracked())),
    ));
    card()
        .rounded(5_f32)
        .child(
            row()
                .gap(12_f32)
                .child(dyn_view(move || {
                    let hint = if enabled.get() {
                        "Turning off the server or changing its address disconnects clients.".into()
                    } else {
                        format!(
                            "Starts on {}. Set a password first with axial-rd-server passwd USER.",
                            address.get()
                        )
                    };
                    description("Remote desktop", hint)
                }))
                .child(reset(
                    draft,
                    |p, d| p.rd_server != d.rd_server,
                    |p, d| p.rd_server = d.rd_server,
                ))
                .child(toggle),
        )
        .child(dyn_view(move || {
            if !enabled.get() {
                return div().hidden();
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
            wrap(16.)
                .justify_end()
                .child(description(
                    "Listen address",
                    "127.0.0.1 is local only. 0.0.0.0 listens on all IPv4 interfaces.",
                ))
                .child(input.w(FIELD_WIDTH))
        }))
}
