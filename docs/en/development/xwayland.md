# Xwayland and the built-in XWM

[日本語](../../jp/development/xwayland.md) · [Contents](../index.md)

With `xwayland: true`, Axial starts one system Xwayland server per session. Direct integration through the [built-in XWM](../../../crates/axial-wl/src/wayland/xwm.rs) is experimental. **X11 sees one display and accepts input from one seat at a time across the entire server.** Apps sharing that server are not isolated.

## Why the X11 display stays fixed

A private `wl_output` gives Xwayland the primary display’s initial upright size and refresh, with origin (0, 0), scale 1 and normal transform. It requires no extra render target or KMS output. Observing a 4K display from a 1280×720 MCP viewport leaves RandR topology, resolution and focus unchanged. The shell still receives actual window visibility by output.

Never narrow [world](wm.md) displacements into finite X11 coordinates. A managed window can sit at `max(0, floor((root_size − window_size) / 2))` on each axis. X11 rectangles may overlap. Hit testing and rendering derive from WM placement.

| Change | XWM behavior |
|---|---|
| Move, swap or camera motion | Skip position configure at unchanged dimensions. Synchronize X11 stacking changes only. |
| Resize | Fit normal windows to base size, increments and aspect ratio, favoring increments on conflict. Request representable dimensions once. |
| `ConfigureRequest` | WM controls managed placement. Reply with actual X11 geometry even on refusal. |
| `ConfigureNotify`, commit | Update actual dimensions and content. Preserve the WM target and avoid a request loop. |

With a parent at X11 (960, 540) and menu at (1040, 570), the offset is 80 right and 30 down. A world parent at (−400, 900) places the menu at (−320, 870). Keep `override_redirect` menus and candidates out of grid placement and directional focus. Draw and hit-test with the same offset. Resolve an anchor through `WM_TRANSIENT_FOR`, XRes-verified process ownership or the focused X11 window for an external IME. Omit unanchored popups.

## XID and window ID lifetimes

1. Set initial placement and map on MapRequest without waiting for pixels. Assign a window ID on the first `xwayland-shell-v1` serial association of a managed window and surface. The Wayland commit can arrive first.
2. Require drawable content before rendering, input and shell listing. Unmap clears association, focus and grabs. Remapping the same X window retains its ID and binds a fresh surface.
3. Retire the ID on destruction or server disconnect so recycled XIDs cannot revive stale requests. Direct close to one window and reject forced disconnection of the shared server.

## Races during seat handoff

Use [single-seat routing](wayland.md) to transfer control on click or explicit focus. XWM and Wayland use separate sockets. Await one XRes reply after X11 focus changes so server-side stacking and focus precede the first click’s hit test. Do not pass X11 keys through the Wayland IME again or transfer preedit to the new target.

The [selection bridge](../../../crates/axial-wl/src/wayland/xwm/selection.rs) keeps CLIPBOARD and PRIMARY separate per seat.

- Use request sequence numbers to identify the acting seat when XFixes events arrive late. A new Wayland copy invalidates older owner notifications and TARGETS replies.
- After identifying the owner, provisionally offer text for ordinary clipboard paste on the same seat while awaiting formats. Keep an ongoing GTK 3 offer for confirmed plain text, update it for additional formats such as images and withdraw it on refusal. Primary selection and history see confirmed formats only.
- In reverse, transfer only with X11 focus and read access. Withdraw XWM offers on handoff, lock or disconnect. Never redirect pending reads to another seat.

The [packaged build](../../../packaging/cargo.py) patches Smithay’s XWM, selections and cursor handling. Without those patches, pasting an image of 64 KiB or more from Wayland into GTK 3 on X11 can stall. Wayland continues if Xwayland fails to start or exits. Restarting Xwayland requires a new login.
