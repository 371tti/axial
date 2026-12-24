# Direct Xwayland integration proposal

[日本語](../jp/xwayland.md) · [Architecture](architecture.md) · [Current X11 settings](guide/settings.md#run-x11-applications) · [#136](../../todo.md#調査と修正)

**Under review · `feat/native-xwm`**. Axial currently [uses Satellite](wayland.md#session-and-shell). This proposal keeps the system `Xwayland` server and brings X11 window management (XWM) into Axial through Smithay. Adoption depends on a comparison in the same environment.

## Goal

**Making a Window visible in another Viewport must preserve the application's resolution, position and input destination.** Observing the screen must leave a game's fullscreen settings and the local keyboard focus alone.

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
- **Trade-off.** An X11 monitor picker lists one display. Axial can still show the same Window on any screen. Test fullscreen under a different aspect ratio, sizes larger than the X11 screen and cross-monitor absolute positioning. Revisit the fixed display if it prevents games from using the required dimensions or pointer range.

For example, with a landscape 4K primary, an MCP session watching a game at 1280×720 leaves the X11 display at 3840×2160. An explicit MCP resize changes only that Window. Advertising physical outputs alone still allows rearrangement on hotplug. A server per Seat makes it difficult to hand off a running app. These are the reasons to evaluate the single display first.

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

## Input and selections

One Seat at a time controls each X server. This restriction spans different X11 applications. Wayland Seat focus remains independent.

- Expose one stable `wl_seat` to Xwayland and reuse [single-Seat routing](wayland.md#connections-using-one-seat-for-input). Transfer control on click or explicit focus requests. Observation, hover and scroll never transfer it. Reject conflicting requests during held input or a grab, without replay.
- Finish leave on the old route before enter on the new one. Use X11Surface keyboard handling for X focus and `WM_TAKE_FOCUS`, avoiding duplicate wl_surface events. On lock, disconnect or target destruction, release affected held input and constraints. Relative motion and pointer lock follow the source Seat.
- Use verified launch context and parentage for placement. The shared server PID cannot identify a launcher. Send normal close to the individual X Window. Never disconnect the shared server or kill a process based on a self-reported PID. Reject force operations if the target cannot be identified safely.
- Bridge Clipboard and PRIMARY only for the controlling Seat. Invalidate old offers and transfers on handoff. X11 applications share a trust domain. Check XIM and cross-application drag and drop separately.

## Startup and failures

- With `xwayland: false`, start nothing. When enabled, the prototype starts [Smithay 0.7.0 XWayland::spawn](https://docs.rs/smithay/0.7.0/src/smithay/xwayland/xserver.rs.html) at session startup. Smithay reserves DISPLAY and the listeners, replacing the existing early bind. Compare startup time and idle overhead with today's on-demand launch.
- [WaylandControl](../../crates/axial-wl/src/wayland.rs) registers the returned Client in its dispatch queue. Use the compositor state in Smithay’s `XWaylandClientData` and keep Axial’s per-connection limits and routing information in user data. Resolve both client types at a common access point. Restrict XWayland Shell to the private connection.
- `ProtocolState` implements both handlers. [X11Wm::start_wm](https://docs.rs/smithay/0.7.0/src/smithay/xwayland/xwm/mod.rs.html) needs a LoopHandle for that type, so Core’s `EventLoop<Runtime<W>>` watches the FD of WL’s `EventLoop<ProtocolState>`. Dispatch it on the same thread with zero timeout only when ready. On Ready, start the XWM and publish DISPLAY to launched apps and private D-Bus activation. Keep dispatching Wayland during startup.
- Report startup failure and continue Wayland startup. On disconnect release only this XWM’s event sources, selections, input routes and Windows. Existing X11 connections cannot be restored. The prototype requires a new login to restart the server. A panic in the built-in code can take down Axial, so handle disappearing targets and connection errors as normal teardown paths.

## Comparison and adoption

Apply [#560](https://github.com/Supreeeme/xwayland-satellite/pull/560) to the Satellite baseline on `dev` to exclude the unrelated exit crash. Replay the same actions on both builds.

| Stage | Acceptance criteria |
|---|---|
| Isolated headless session | Mix X11 and Wayland windows, remap them and vary parent/child destruction order. Wayland apps and input survive X server exit |
| Multiple cameras | Place two X11 Windows apart in the World. Click a marker at negative World coordinates from different zoom levels. The target and local coordinates are correct even when the Windows overlap in X11. Adding and removing a read-only view leaves RandR, configure and focus unchanged |
| Contention | Reject handoff during a keystroke or drag, allow it after release. Disconnect leaves no stuck or duplicate input and no clipboard transfer from the previous Seat |
| Hardware | With landscape and portrait 4K displays plus MCP, check Discord menus and typing, Endfield fullscreen, aiming and relative motion, and independent input while the physical display is locked |

Record WindowId, XID, source Seat, X11 geometry, WM Rect and event order. Keep typed content out of traces. Evaluate misalignment and input freezes separately. Compare existing X11 workflows, idle cost and added code as well. If adopted, replace Satellite startup, dependencies and installation instructions together. Keep the branch out of `dev` unless it demonstrates an improvement.
