# Direct Xwayland integration proposal

[日本語](../jp/xwayland.md) · [Architecture](architecture.md) · [Current X11 settings](guide/settings.md#run-x11-applications) · [#136](../../todo.md#調査と修正)

**Under review · `feat/native-xwm`**. Axial currently [uses Satellite](wayland.md#session-and-shell). This proposal keeps the system `Xwayland` server and brings X11 window management (XWM) into Axial through Smithay. Adoption depends on a comparison in the same environment.

## First milestone

**The first milestone must support everyday work across X11 and Wayland apps.** Viewing a Window from another Viewport must preserve its position, resolution and input destination.

In addition to launch and close, move, resize, fullscreen and restore, menus, keyboard and mouse input, require **Japanese input, bidirectional copy and paste, and middle-click paste of selected text**.

Run one Xwayland server per session. X11 sees one display and accepts input from one Seat at a time. Axial retains its existing displays and Seats.

### Observations

With a 3840×2160 landscape display, a 2160×3840 portrait display and a 1280×720 MCP viewport, X11 reported the same origin for the portrait and MCP outputs. Satellite 0.8.3 logged the same Surface switching from landscape to portrait and back as virtual and physical outputs alternated as primary. Its [output enter handler](https://github.com/Supreeeme/xwayland-satellite/blob/v0.8.3/src/server/event.rs#L197-L241) calls the [focus and primary output code](https://github.com/Supreeeme/xwayland-satellite/blob/v0.8.3/src/xstate/mod.rs#L1381-L1438). The cause of the input freeze remains open. [Satellite exiting when a temporary output disappears](guide/workarounds.md#xwayland-output) is a separate issue.

## Responsibilities

```text
X11 app ─ Xwayland ┬─ X11Wm ───────┐
                   └─ wl_surface ──┤
Wayland app ── xdg + wl_surface ───┤
                                   ↓
                          WL   Protocol handling
                                   ↓
                          Core WindowId + Surface ↔ WM placement
                                   ↓
                          Rendering and hit-testing
```

| Owner | Responsibility |
|---|---|
| `axial-wl` | Xwayland connection, XWM, XID to Surface association, output and input devices exposed to X11, protocol replies |
| `axial-core` | Session-wide WindowId, launching Seat, mapped Surfaces and Textures, integration with existing rendering and input |
| `axial-wm` | Target Rect in the World, stacking order, focus policy, size constraints, maximization, fullscreen and restore |

The [Desktop window table](../../crates/axial-core/src/desktop.rs) currently requires a `ToplevelSurface`. Use Smithay’s `desktop::WindowSurface` (Wayland / X11) and handle the differences in title, class, parent, size hints, configure, activate and close at the protocol boundary. Rendering and hit-testing consume the associated `WlSurface`. WMC, Shell, RD, MCP and Renderer keep their common placement and buffer paths.

## The display exposed to X11

Advertise one private `wl_output` to Xwayland. Use the primary display’s **upright size at normal zoom** and refresh rate at startup. Headless uses its initial output. Keep the top left at (0, 0), scale 1 and transform normal for the lifetime of the X server. Report matching xdg-output geometry. This requires no extra KMS output, render target, Seat or interactive Viewport.

- Distinguish clients when [advertising outputs](../../crates/axial-wl/src/wayland/screencopy.rs). Xwayland sees only its private output. Desktop apps, Shell and capture connections retain their existing views. Track X11 Surface membership separately from the actual per-Window visibility reported to the Shell.
- Camera movement, zoom, hotplug and RD or MCP session changes leave RandR topology and the primary output unchanged. A change in the number of views must never generate an X11 configure or focus request.
- With a landscape 4K primary, an MCP session observing at 1280×720 leaves the X11 display at 3840×2160. An X11 app cannot select a second monitor, but Axial can show the same Window on any screen.

### Coordinates and sizes

The X11 root is finite with a top-left origin. The World uses [upward-positive Rect coordinates](wm.md#world-and-rect) and permits negative positions. A managed Window has independent X11 and World positions. Center it in the X11 root, starting each axis at `max(0, floor((root length − window length) / 2))`. Different Windows may overlap in X11. Never narrow World displacements or camera coordinates to X11 integers.

| Operation | X11 behavior |
|---|---|
| Move, swap or operate a camera | With unchanged size, omit position configure. Synchronize the order among X11 windows only when stacking changes |
| Resize or go fullscreen | Resolve the target through common placement rules using the requesting Seat’s Viewport. Check size hints and X11 representability, then request the changed dimensions and X11 position once |
| Client ConfigureRequest | Apply shared size constraints. The WM controls managed positions. Report the resulting X11 geometry even when declining a request |
| ConfigureNotify or delayed buffer commit | Update actual X11 dimensions and content. Preserve the WM target and avoid repeating the request |

Use [normal hit-testing](wayland.md#input-hit-testing). Given the content’s top-left World edge `(L,T)` at its target placement, local coordinates at normal zoom are `(x−L,T−y)`. Send Surface-local pointer coordinates to Xwayland. Add the X11 top-left offset only when root coordinates are needed. Do not reapply animation offsets or rotation.

For example, a parent at (960,540) in X11 and a menu at (1040,570) differ by (80,30). If the parent content begins at World (−400,900), the menu begins at (−320,870). Preserve the difference as the parent moves. Each camera draws and hit-tests that same placement.

## Window lifetime

1. Assign a WindowId on the first managed MapRequest. Proceed with initial placement and `set_mapped(true)`. Waiting for a buffer here can prevent mapping.
2. Match the X11Surface and wl_surface by [xwayland-shell-v1](https://wayland.app/protocols/xwayland-shell-v1) serial, independent of X11 event and Wayland commit order. Require a map, an association and drawable content before rendering, accepting input or listing the Window in the Shell.
3. On unmap, remove the presentation, focus, grabs and Surface association. Keep the ID on remap of the same X Window and associate the new Surface. Retire the ID on destroy or server disconnect. Reused XIDs must never revive stale operations.
4. Manage ordinary transient dialogs. For `override_redirect` menus and tooltips, honor X11 geometry and order. Exclude them from grid placement, forced configure and normal focus traversal. Prefer a valid transient parent, then the Window of the same X client that received the triggering action. If neither is known, position it independently relative to the initiating view at normal zoom. Never attach it to an unrelated app.

## Input

One Seat at a time controls each X server. This restriction spans different X11 applications. Wayland Seat focus remains independent.

- Expose one stable `wl_seat` to Xwayland and reuse [single-Seat routing](wayland.md#connections-using-one-seat-for-input). Transfer control on click or explicit focus requests. Observation, hover and scroll never transfer it. Reject conflicting requests during held input or a grab, without replay.
- Finish leave on the old route before enter on the new one. Use X11Surface keyboard handling for X focus and `WM_TAKE_FOCUS`, avoiding duplicate wl_surface events. On lock, disconnect or target destruction, release affected held input and constraints. Relative motion and pointer lock follow the source Seat.
- Use verified launch context and parentage for placement. Send close to the individual X Window. Reject forced disconnect and kill for X11 in the first milestone to protect the shared server and unrelated apps.

### Clipboard and primary selection

Connect [Axial’s per-Seat selections](../../crates/axial-wl/src/wayland.rs) to Smithay’s XWM. Keep `CLIPBOARD` and `PRIMARY` independent. Require UTF-8 text including Japanese and PNG images for the clipboard, and selected text for the primary selection.

- When an X11 app copies, offer its formats to the controlling Seat. In the reverse direction, announce available formats when that Seat focuses X11 or changes its selection. Transfer only the requested format through a file descriptor on paste. Suppress echoes to the source. The Shell continues to manage history.
- After the same Seat switches focus from X11 to Wayland, pasting still works while the X11 source is valid. An X11 request to read a Wayland selection requires X11 focus and read access on the controlling Seat.
- On handoff, lock or disconnection of the controlling Seat, or Xwayland exit, withdraw the offers published by the XWM. Never redirect old requests to a new Seat. Preserve selections owned by Wayland apps. Applications on a shared X server are not isolated from each other.

### Japanese input

Reuse the [application launcher’s IME settings](../../crates/axial-core/src/runtime/clients.rs). Preserve [per-Seat IME handling](wayland.md#ime-seat) for Wayland apps. Provide X11 apps with the environment for GTK and Qt input modules and XIM.

- For `ime: fcitx5`, set `XMODIFIERS=@im=fcitx` following [Fcitx5’s X11 guidance](https://fcitx-im.org/wiki/Using_Fcitx_5_on_Wayland). Once the XWM is ready, use [OpenX11Connection](https://github.com/fcitx/fcitx5/blob/master/src/modules/dbus/dbusmodule.cpp) if the running Fcitx5 instance has no connection to Axial’s DISPLAY. Leave other sessions connected.
- For `ime: ibus`, set `XMODIFIERS=@im=ibus`. For `ime: inherit`, preserve inherited input settings. Use the same DISPLAY and IME settings for direct launches and private D-Bus activation.
- Do not send keys routed to X11 through the Wayland IME a second time. Position X11 candidate windows relative to the input Window even across processes, preserving keyboard focus. On a change of controlling Seat or input target, notify the previous target of focus loss. Never transfer preedit text to a new target. XIM and toolkit input modules may share input modes across Seats.

## Startup and failures

- With `xwayland: false`, start nothing. When enabled, the prototype starts [Smithay 0.7.0 XWayland::spawn](https://docs.rs/smithay/0.7.0/src/smithay/xwayland/xserver.rs.html) at session startup. Smithay reserves DISPLAY and the listeners, replacing the existing early bind.
- [WaylandControl](../../crates/axial-wl/src/wayland.rs) registers the returned Client in its dispatch queue. Use the compositor state in Smithay’s `XWaylandClientData` and keep Axial’s per-connection limits and routing information in user data. Resolve both client types at a common access point. Restrict XWayland Shell to the private connection.
- `ProtocolState` implements both handlers. [X11Wm::start_wm](https://docs.rs/smithay/0.7.0/src/smithay/xwayland/xwm/mod.rs.html) needs a LoopHandle for that type, so Core’s `EventLoop<Runtime<W>>` watches the FD of WL’s `EventLoop<ProtocolState>`. Dispatch it on the same thread with zero timeout only when ready. On Ready, start the XWM and publish DISPLAY to launched apps and private D-Bus activation. Keep dispatching Wayland during startup.
- Report startup failure and continue Wayland startup. If Xwayland exits, remove only this XWM’s event sources, input routes and Windows. Restarting Xwayland requires a new login.

## Acceptance criteria

In an isolated session, place two X11 Windows apart in the World. Even when they overlap in X11, a click must reach the intended Window at the correct coordinates. Wayland apps must still respond to input after Xwayland exits.

On hardware, verify that both applications use X11. Compare the same actions against Satellite with the [exit crash fix](https://github.com/Supreeeme/xwayland-satellite/pull/560) applied.

| Target | Expected behavior |
|---|---|
| Discord | After moving and resizing, menu items respond where they appear. The app can close and reopen |
| Japanese input | In Discord and an XIM application, toggle Japanese input repeatedly with the Hankaku/Zenkaku key. After moving the Window, select candidates near the input field, commit and cancel. Switching focus during composition never commits text to another field |
| Copy and paste | Paste Japanese text and PNGs in both directions between X11 and Wayland. Paste a screenshot into Discord. Middle-click pasting selected text leaves the clipboard unchanged |
| Endfield | Keyboard and relative mouse input work after fullscreen changes and switching back from another app. Losing focus releases pointer lock |
| Landscape and portrait 4K displays plus MCP | Starting and ending observation leaves display and local input unchanged. Transferring control and returning it leaves no stuck or duplicate input and grants no access to another Seat’s Wayland clipboard |

Evaluate misalignment and input freezes separately. Handle drag and drop across X11 and Wayland separately. Decide whether to replace Satellite after reviewing these results and the impact on everyday use.
