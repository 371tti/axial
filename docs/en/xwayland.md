# Direct Xwayland integration

[日本語](../jp/xwayland.md) · [Architecture](architecture.md) · [Current X11 settings](guide/settings.md#run-x11-applications)

**Prototype** — With `xwayland: true`, Axial runs the system Xwayland server and [manages X11 windows through Smithay](../../crates/axial-wl/src/wayland/xwm.rs). Adoption depends on comparison with Satellite on hardware.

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

The [Desktop window table](../../src/desktop.rs) stores both XDG and X11 windows as `Toplevel`. The X11 variant retains its `WlSurface` for cleanup after disassociation. Rendering, hit-testing, WMC, Shell, RD and MCP share placement and buffers.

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

In normal mode, fit the content inside the grid allocation using the base size, resize increments and aspect ratio in [WM_NORMAL_HINTS](https://xorg.freedesktop.org/archive/current/doc/xorg-docs/icccm/icccm.html#WM_NORMAL_HINTS_Property). Preserve the actual size for drawing and input. Increments take priority if they conflict with the ratio. Maximized and fullscreen windows fill their allocations.

Use [normal hit-testing](wayland.md#input-hit-testing). Given the content’s top-left World edge `(L,T)` at its target placement, local coordinates at normal zoom are `(x−L,T−y)`. Send Surface-local pointer coordinates to Xwayland. Add the X11 top-left offset only when root coordinates are needed. Do not reapply animation offsets or rotation.

For example, a parent at (960,540) in X11 and a menu at (1040,570) differ by (80,30). If the parent content begins at World (−400,900), the menu begins at (−320,870). Preserve the difference as the parent moves. Each camera draws and hit-tests that same placement.

## Window lifetime

1. On MapRequest, set the initial position and call `set_mapped(true)` without waiting for a buffer.
2. Assign a WindowId on the first [xwayland-shell-v1](https://wayland.app/protocols/xwayland-shell-v1) serial association between a managed X11Surface and a wl_surface. The initial Wayland commit may arrive first. Require drawable content before rendering, accepting input or listing the Window in the Shell.
3. On unmap, remove the presentation, focus, grabs and Surface association. Keep the ID on remap of the same X Window and associate the new Surface. Retire the ID on destroy or server disconnect. Reused XIDs must never revive stale operations.
4. Manage transient dialogs. Keep `override_redirect` menus and candidates out of the grid and focus traversal. Follow `WM_TRANSIENT_FOR` to a managed ancestor and use the same offset for rendering and input. Without a parent, prefer a window belonging to the same process as verified by XRes. If several match, use the focused one among them. Candidates from a separate IME process follow the focused X11 window. Omit popups without a known anchor.
5. Route `_NET_ACTIVE_WINDOW` through the controlling X11 Seat. The WM's usual rules for restoring minimized windows, session locks and grabs apply.

## Input

One Seat at a time controls each X server. This restriction spans different X11 applications. Wayland Seat focus remains independent.

- Expose one stable `wl_seat` to Xwayland and reuse [single-Seat routing](wayland.md#connections-using-one-seat-for-input). Transfer control on click or explicit focus requests. Observation, hover and scroll never transfer it. Reject conflicting requests during held input or a grab, without replay.
- Finish leave on the old route before enter on the new one. Use X11Surface keyboard handling for X focus and `WM_TAKE_FOCUS`, avoiding duplicate wl_surface events. On lock, disconnect or target destruction, release affected held input and constraints. Relative motion and pointer lock follow the source Seat.
- XWM and Wayland use separate sockets. On X11 focus changes, wait for one XRes reply so the X server processes stacking and focus before hit-testing the first click.
- Use verified launch context and parentage for placement. Send close to the individual X Window. Reject forced disconnect and kill for X11 in the first milestone to protect the shared server and unrelated apps.

### Clipboard and primary selection

[Axial’s XWM integration](../../crates/axial-wl/src/wayland/xwm/selection.rs) keeps the clipboard (`CLIPBOARD`) and the middle-click selection (`PRIMARY`) independent for each Seat. A paste transfers only the requested format through a file descriptor. The Shell manages history.

- **From X11 to Wayland** — XWM request sequence numbers mark each Seat’s X11 focus interval. Even if an XFixes ownership notification arrives late, Axial accepts it only for the Seat that held focus during that interval. A new Wayland copy invalidates older notifications and format replies (`TARGETS`) for that selection.
- **Before the list of formats arrives** — Once Axial accepts an ownership change, switching the same Seat to Wayland lets the destination app request `text/plain;charset=utf-8` or `text/plain` from `CLIPBOARD` provisionally. Axial sends the request to X11 with that owner’s timestamp and continues processing other input. The new contents may be unavailable before the ownership notification arrives.
- **When formats are confirmed** — If both formats are present and the only other targets are X11 control targets or legacy text formats, Axial keeps the destination’s offer so GTK 3 can finish a pending read. It updates the offer for other formats such as PNG and withdraws a provisional offer if the owner refuses the query. Only confirmed formats are advertised for `PRIMARY` and to clipboard history clients.
- **From Wayland to X11** — Axial announces formats when the controlling Seat focuses X11 and when its selection changes while focused. A read requires X11 focus and read access on that Seat. Axial does not send X11 selections back to X11.
- On handoff, lock or disconnection of the controlling Seat, or Xwayland exit, withdraw the offers published by the XWM. Never redirect old requests to a new Seat. Preserve selections owned by Wayland apps. Applications on a shared X server are not isolated from each other.

**Clipboard source Seat**. If a Wayland app sends a copy request on another Seat’s `wl_data_device`, Axial redirects the write only when a recent input serial identifies the originating Seat. The app must have bound that Seat and still meet the input routing, keyboard focus and lock checks. Paste permissions stay the same. If the app cannot see the originating Seat, Axial does not write to the primary Seat. See the [GTK 3 workaround](guide/workarounds.md#gtk-clipboard).

Incremental image transfers (INCR) monitor property deletion on the InputOnly window used by GTK 3. Color changes update `Net/ThemeName` in XSettings and flush the change without waiting for another X11 request.

`run.sh`, tests and Linux package builds use the [build script](../../packaging/cargo.py) to apply [XWM fixes](../../packaging/patches/smithay-xwm.patch), [Seat selection and clipboard notifications](../../packaging/patches/smithay-selection.patch), [cursor routing](../../packaging/patches/smithay-cursor.patch) and [synchronized subsurface fixes](../../packaging/patches/smithay-subsurface.patch) to a copy of the pinned Smithay source. The shared Cargo cache stays unchanged.

Use the same script for direct builds. Plain `cargo build` omits these fixes and can stall when pasting images of 64 KiB or more from Wayland into a GTK 3 X11 application.

```sh
python3 packaging/cargo.py build --locked -p axial -p axial-ui
```

### Japanese input

Reuse the [application launcher’s IME settings](../../src/runtime/clients.rs). Preserve [per-Seat IME handling](wayland.md#ime-seat) for Wayland apps. Provide X11 apps with the environment for GTK and Qt input modules and XIM.

- For `ime: fcitx5`, set `XMODIFIERS=@im=fcitx`. On a private D-Bus, Fcitx inherits DISPLAY at activation. On a shared bus, call [OpenX11Connection](https://github.com/fcitx/fcitx5/blob/master/src/modules/dbus/dbusmodule.cpp) once the XWM is ready and keep other sessions connected.
- For `ime: ibus`, set `XMODIFIERS=@im=ibus`. For `ime: inherit`, preserve inherited input settings. Use the same DISPLAY and IME settings for direct launches and private D-Bus activation.
- Do not send keys routed to X11 through the Wayland IME a second time. Position X11 candidate windows relative to the input Window even across processes, preserving keyboard focus. On a change of controlling Seat or input target, notify the previous target of focus loss. Never transfer preedit text to a new target. XIM and toolkit input modules may share input modes across Seats.

## Startup and failures

- With `xwayland: false`, start nothing. Otherwise [XWayland::spawn](https://github.com/Smithay/smithay/blob/d54371145b17a8408d28ba9948af90f2887a9e36/src/xwayland/xserver.rs) reserves the listeners. Pass DISPLAY to apps and private D-Bus activation at startup and keep dispatching Wayland while waiting for Ready.
- [WaylandControl](../../crates/axial-wl/src/wayland.rs) registers the returned Client in its dispatch queue. Use the compositor state in Smithay’s `XWaylandClientData` and keep Axial’s per-connection limits and routing information in user data. Resolve both client types at a common access point. Restrict XWayland Shell to the private connection.
- On Ready, call `X11Wm::start_wm`. The Runtime’s `EventLoop<Runtime<W>>` watches the FD of the WL `EventLoop<ProtocolState>`. Dispatch on the same thread with zero timeout only when ready.
- Report startup failure and continue Wayland startup. If Xwayland exits, remove only this XWM’s event sources, input routes and Windows. Restarting Xwayland requires a new login.

## Acceptance criteria

Run `./test.sh case xwayland` for the [GTK 3 case](../../tests/cases/xwayland/test.py). It checks first-click coordinates and key delivery from different Seats, client sizes after entering and leaving fullscreen, and input to Wayland apps after Xwayland exits.

The clipboard check holds back the X11 `TARGETS` reply while the Wayland app receives a paste request and another key. Once the owner responds, the first paste must return the new Japanese text. The case also compares PNG pixels in both directions, checks that the other Seat keeps its image and verifies that changing the primary selection leaves the clipboard intact.

On hardware, verify that both applications use X11. Compare the same actions against Satellite with the [exit crash fix](https://github.com/Supreeeme/xwayland-satellite/pull/560) applied.

| Target | Expected behavior |
|---|---|
| Discord | After moving and resizing, menu items respond where they appear. The app can close and reopen |
| Japanese input | In Discord and an XIM application, toggle Japanese input repeatedly with the Hankaku/Zenkaku key. After moving the Window, select candidates near the input field, commit and cancel. Switching focus during composition never commits text to another field |
| Copy and paste | Paste Japanese text and PNGs in both directions between X11 and Wayland. Paste a screenshot into Discord. Middle-click pasting selected text leaves the clipboard unchanged |
| Endfield | Keyboard and relative mouse input work after fullscreen changes and switching back from another app. Losing focus releases pointer lock |
| Landscape and portrait 4K displays plus MCP | Starting and ending observation leaves display and local input unchanged. Transferring control and returning it leaves no stuck or duplicate input and grants no access to another Seat’s Wayland clipboard |

Evaluate misalignment and input freezes separately. Handle drag and drop across X11 and Wayland separately. Decide whether to replace Satellite after reviewing these results and the impact on everyday use.
