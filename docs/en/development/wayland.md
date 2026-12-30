# Wayland state application and input routing

[日本語](../../jp/development/wayland.md) · [Contents](../index.md)

Each connection sees its own [Wayland globals](../api/wayland.md). Event handling must also resolve **the acting seat, the client-visible device and the authorized target**. While physical displays are locked, the IME should still return unhandled keys to a seat on an independent viewport. Hardware verification is pending under [#45](../../../todo.md).

## From commit to drawing

[WL](../../../crates/axial-wl/src/wayland.rs) distinguishes receiving a request from Smithay applying state. Synchronized children and [pending acquires](buffers.md) must not appear early. [Update the desktop together](../../../src/runtime/wayland.rs) with applied parent and child content, geometry and order before invoking the WM. Process updates in order and render the latest applied state. Atomicity ends at this event boundary.

Pixel-only updates need no new hit test when placement and pointer remain still. Input region changes matter even without new pixels. Callback-only commits still require role validation.

## Resolving the source seat

1. For a [shared device](../../../src/input/devices.rs), choose the candidate with the latest physical key or button press. Use the first candidate without history and the primary seat without candidates. Motion, scrolling, repeats, RD and MCP do not change the choice.
2. Pin the route for a chord, drag or gesture. Forward the first press and final release per seat and code. On unplug, remove only that device’s contribution. Nested [`with_seat`](../../../src/input.rs) calls restore the caller’s seat even on error.
3. Limit external input to the leased seat. On return, clear pressed state, grabs, modifier locks, IME, routes and activation tokens. Defer a physical seat reassignment as a unit if capacity is insufficient. Slots still handling a connection stay reserved.

## Routing to single-seat clients

[Routing](../../../crates/axial-wl/src/wayland/routing.rs) counts seats with live keyboards and pointers separately per connection. Binding `wl_seat` alone does not count. If only the pointer is single-seat, forward only pointer input. When each device class selects a different single seat, keep ordinary delivery.

- Click, directional focus, WMC and restore can transfer control of ordinary windows. Reject transfers during held input or grabs without replaying the click. Hover and scrolling cannot transfer control. Finish leave before enter and modifiers on the new route, then send the first key.
- Focus, serials, IME and clipboard authorization remain with the source. Match returned cursor changes against connection, device and enter serial. Update only the original seat.
- Record the owner seat and output before passing WMC its dedicated `WAYLAND_SOCKET`. Exclude that layer from other seats’ hit tests. Unowned overlays and lock screens keep normal per-seat delivery.

## Hit testing and launch context

Search in reverse paint order across Background, Bottom, windows, Top and Overlay. Layers stay fixed to outputs. For windows, project through [target geometry](wm.md) from output to world, window and surface. Cutout corners expose targets behind them while existing grabs persist. Popups escape parent clipping. Constrain them to the grabbing or parent-acting seat’s view, or the layer’s output for layer popups.

Resolve new-window placement using parentage, a valid activation token and input associated with the process or its ancestors. If tracing fails, use a recent shortcut launch or trusted shell layer interaction once when it identifies a unique seat in the last five seconds. Ambiguity selects the primary seat. This inference grants no shell privileges.

## Keys during an IME handoff

A dedicated [IME](../../../crates/axial-wl/src/wayland/ime.rs) connection belongs to one seat. When a connection uses a single text-input seat, discard the previous composition and require the new field to be enabled before committing. Camera motion alone preserves composition. Direct GTK and Qt D-Bus input modules bypass this mechanism.

When no keys are held, a seat can defer keys before XKB between enter and the activation and grab response. Drain on the matching response. Resume ordinary delivery at 16 ms or 32 press and release events. Losing focus discards pending keys. Keys held before first activation survive GTK’s initial enable → disable → enable sequence.

## Authorization and withdrawal

- Shell access requires the launched PID or its direct child matching a `shell_helpers` executable by device number and inode. `clipboard_helpers` uses the same file check without parentage and grants selection management only.
- On [physical lock](../../../crates/axial-wl/src/wayland/surface/lock.rs), stop ordinary input and capture on physical outputs. Cover unready screens with a solid color. Send `locked` after all switch. Locker failure leaves them locked. Independent viewports and permitted window captures continue, so the lock provides no world isolation.
- [Output withdrawal](../../../crates/axial-wl/src/wayland/fixes.rs) allows for racing binds. In packaged builds, v2 acknowledgments are tracked per registry and cleared on registry destruction or disconnection. Only connections without v2 use the five-second grace period. Recycle a name after all waits end.
