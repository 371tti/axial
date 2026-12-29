# Wayland, Input, and Shell

[日本語](../jp/wayland.md)

[Architecture](architecture.md) · [Wayland API map](wayland-api.md) · [Coordinate system](wm.md#world-and-rect) · [Frame notifications](frames.md#frame-callback)

## Exposed Features

Use Smithay. Provide `wl_compositor`, `wl_shm`, `wl_subcompositor`, `wl_output`, `wl_seat`, and `xdg_wm_base`, as well as `zwlr_layer_shell_v1`, `zxdg_output_manager_v1`, and `ext_foreign_toplevel_list_v1` to the Shell. Expose `zwp_linux_dmabuf_v1` when GPU sharing requirements are met. With the default `decorations: none`, report ServerSide for xdg-decoration v1 and None for KDE server-decoration. Axial draws no title bar. Set `client` for application decorations.

For the [standard build](../../packaging/cargo.py), `packaging/cargo.py` patches copies of the pinned Smithay and wayland-backend sources to enable `wl_compositor` v7 and `wl_fixes` v2. Running `cargo build` directly without the patches gives v6 and v1 respectively.

Axial sends each `wl_surface` created with `wl_compositor` v6 or later a preferred buffer scale of 1 and a `normal` transform once at creation. Several Viewports can share the same Surface, so Axial applies zoom and rotation separately when composing each Viewport. Applications can submit buffers with a different scale or transform.

In v7, existing surfaces and regions remain usable after `wl_compositor.release`. Each `wl_surface.get_release` request applies to the last buffer attached for the next commit. Axial sends `wl_callback.done(0)` once per request when that use ends. A commit with no new attachment or a final NULL attachment raises `wl_surface.error.no_buffer` if a release was requested. See [per-commit buffer release](buffers.md#per-commit-buffer-release) for synchronized subsurfaces, DMA-BUFs and the relationship to `wl_buffer.release`.

Handle `wp_viewporter` cropping and scaling in Surface coordinates after applying Buffer Transform and Scale. Determine rendering and input against destination dimensions, and map the crop back to Buffer coordinates when sampling. Apply DMA-BUF Y inversion last.

Follow each Wayland protocol specification for request, event, error, and object lifetimes. Meet mandatory requirements for implemented Versions, including required related Interfaces. Do not expose unimplemented Extensions.

Use a single-use token valid for 5 seconds for raising a Window, after validating the Seat focus and input Serial. Invalidate it when the Seat is reassigned. Limit clipboard management APIs to the authorized Shell and `clipboard_helpers`.

Treat parent-child relationships across processes with the same stacking order. Initially place a child with a parent at the Viewport center, and prefer focus on modal children when raising their parent. Do not send relative motion consumed by the WM to the application.

For initial Popup placement and repositioning, calculate constraints in the Viewport of the Seat holding the grab or operating the parent Window. Account for parent Popup offsets in nested menus. Layer Popups use the output of their Layer.

Support basic Toplevels, Popups, Subsurfaces, and Cursors. Composite Cursors through the normal rendering path.

### Per-connection resource limits

After processing a batch of requests, Axial disconnects a client if it holds more than 4,096 live objects or more than 64 `wl_callback` objects. The total includes server-created objects such as clipboard offers created between requests. Pending `wl_surface.frame` and `wl_surface.get_release` callbacks share the same limit. Completed `wl_display.sync` callbacks no longer count.

In the standard build, the Wayland backend updates counts as it allocates and releases IDs. The unpatched build counts all objects at each check. Axial computes a breakdown by type only when a client exceeds a limit. It logs the connection ID, PID, executable name if available and whether the connection belongs to Xwayland. The PID and executable can identify Axial itself because Axial creates the Xwayland socket pair. The client receives the affected category, count and limit in `wl_display.error`.

### Shell and World

`ext-workspace-v1` places all desktop outputs in one group and reports the shared World as one active, read-only workspace. Adding a Seat or Viewport preserves this workspace. Clients also receive membership for outputs they bind later. KDE output order lists connected physical outputs in registration order, then published virtual outputs in ID order. The first is primary. Capture-only connections cannot enumerate these globals.

KDE idle shares per-Seat idle monitoring. Simulated activity resets only the requesting timer. KDE keystate has no Seat argument, so only authorized Shell connections receive the primary Seat’s lock indicators.

### Global removal

When withdrawing an output, the standard build sends `wl_registry.global_remove` only to live registries that could see the output. Axial accepts `bind` requests already in flight. It removes the global and frees the name for reuse once all notified registries have finished with it.

- A client with a `wl_fixes` v2 binding must reply once to each notification with `ack_global_remove(registry, name)`, even if it never bound the output. Unexpected or duplicate replies raise `wl_fixes.error.invalid_ack_remove`.
- Only clients without a v2 binding get a five-second grace period from withdrawal. Axial continues waiting for v2 replies after that deadline. `destroy_registry` clears pending notifications for that registry. Disconnecting clears all pending notifications for the client. The unpatched build applies the five-second grace period to all clients.

The standard build tracks at most 4,096 pending `(registry, name)` pairs per connection, separately from the live object limit. This includes both outstanding acknowledgements and notifications in their grace period. On overflow Axial sends `wl_display.error` with `no_memory` and disconnects only that client.

## Committing Surface State

Do not introduce an independent Transaction System. Use Smithay's state-commit mechanism for Wayland Pending State and synchronized Subsurface atomicity.

```text
Protocol Commit
    → Smithay State Applied
    → Reflect All Related Surface Changes
    → Notify WM / Apply Actions
    → Invalidate
```

- Distinguish a Commit notification from the actual state commit.
- Do not render uncommitted state from synchronized Subsurfaces independently.
- Make committed parent and child Content, Geometry, and Order all visible before rendering.
- When processing a committed Buffer, validate reads and required allocations. On failure, do not render inconsistent state. Handle failure in a protocol-compliant way.
- WM may change multiple Windows in one `update` call.
- If multiple Commits are applied before rendering, reflect them in order and render the latest committed state.

The EventLoop processing boundary provides atomicity. Do not provide atomicity or rollback across asynchronous work or external Protocol requests.

## Input

[Physical seats](guide/settings.md#physical-input-seats) are advertised in configuration order at startup. The primary control socket remains `axial-seat0.sock`. Additional physical seats have no dedicated viewport or control socket.

### Shared devices and keyboard focus

1. Keep eligible seats in configuration order for each device. A path can appear on several seats. Use the primary seat for unassigned devices and the first eligible seat when there is no activity history.
2. The first key or button press on a device selects its seat. Shared devices choose the most recently selected eligible seat, with exactly one destination. Motion, scrolling, key repeat, RD and MCP leave that selection unchanged. `next_seat` cycles within the physical keyboard’s assignments.
3. Pin a device to its destination for the entire chord, drag or gesture. A selection on another device cannot redirect releases. Aggregate the first press and last release per seat and code. Unplugging removes that device’s presses.
4. Apply the chosen seat’s keyboard focus, grab, IME, shortcuts and lock policy. Switching preserves independent window focus. A seat with no focus cannot redirect typing to another seat. Single-seat compatibility projection follows physical routing.
5. Reload once all input is released. Keep the primary slot and match additional seats by name. Prefer active physical slots for renames. Use free physical slots before unused spares. A control connection holds its slot from acceptance through disconnect cleanup. Defer the entire assignment change if capacity is insufficient. Clear focus, IME and input routes before returning a removed seat.

### Input management

WL manages Input Devices, Seats, Serials, Focus, and Grabs. WM decides whether to consume input, focus policy, and Window operations.

Apply `keyboard-shortcuts-inhibit` to the pair of Seat and keyboard-focused Surface, and forward shortcuts including media keys. Keep physical-keyboard VT switching and Axial exit via `Ctrl + Alt + Shift + Esc` on the primary Seat. While inhibition is active, pass `Ctrl + Alt + Esc` to the application.

For `pointer-constraints`, determine activation during movement when keyboard and pointer focus belong to the same Seat. Constrain coordinates to the intersection of the Surface, input-region, and specified-region rectangles. Continue sending relative motion while locked. Do not activate constraints specified using multiple rectangles or exclusion regions.

When the pointer enters a Surface, report its position with `wl_pointer.enter`. Do not send the incoming delta to that Surface. Subsequent movement within the same Surface also delivers relative motion.

### Seat-Scoped Input Interface

Physical devices, virtual Wayland input, and RD input determine the target Seat and event at the input-source boundary, then pass them to common processing. Preserve per-Seat ordering of key/button presses and releases, pointer motion, and scrolling, and apply the same rules to WM operations and forwarding to Clients.

Axial manages preallocation of Seats, lending them to connections, and assigning them to Viewports. Send external input only to Seats authorized for that connection. If unassigned, do not forward to another Seat or Viewport. Keep input state separate even when multiple Seats operate the same Viewport. On disconnect, release that Seat's pressed inputs before returning it to the pool.

For external exposure, prefer an existing Wayland protocol that guarantees delivery to the authorized Seat. Do not bring source-specific protocols or connection methods into common processing.

<a id="ime-seat"></a>
### Per-Seat IME isolation

When an application enables `text-input-v3` on the source Seat, Axial connects it to that Seat’s `input-method-v2`. One Fcitx5 process shares dictionaries and learning data. Use `ShareInputState=No` in Fcitx5 for separate input modes. Axial leaves the user’s settings unchanged.

- **Connections.** Axial provides a private Wayland connection at startup for each fixed Seat and on claim for each pooled Seat. [WMC’s Seat visibility rules](#connections-using-one-seat-for-input) expose only the owner’s `wl_seat`, restricting the input method and virtual keyboard to that Seat. View-only connections receive no IME.
- **Field handoff.** When a client binds multiple keyboards but creates text inputs on only one Seat, hand off the field using the new owner’s keyboard. The previous Seat loses focus even if it focused another window on that connection. Discard its unfinished edits and wait until the new owner enables the field before committing.
- **Early keys.** After `enter`, the application must enable the field and Fcitx5 must acquire its keyboard grab. Axial queues early keys per Seat before XKB unless a key is already held. A `commit` acknowledging the current activation releases the queue in order. Normal delivery resumes at the 16 ms deadline or after 32 press and release events even if the IME never replies. Other Seats keep working.
- **Cancellation.** Losing focus discards buffered keys. A field change within the same window also discards keys buffered after activation. Keys buffered before the first activation survive GTK’s initial `enable → disable → enable` sequence.
- **Composition lifetime.** Candidates and commits follow the field focused by that Seat. Moving or switching Viewports preserves composition when the same field stays focused. Returning a pooled Seat closes its private connection, cancels unfinished composition and releases grabs. Its next user gets a new connection.
- **Scope.** Axial never commits text to another Seat’s field when the source Seat has no active field. The GTK and Qt `fcitx` modules connect directly to Fcitx5 over D-Bus, outside this isolation. Simultaneous composition in the same field is also outside the guarantee.

<a id="ime-routing"></a>
### RD key and IME routing (#44 and #45, under investigation)

- Normalize each Windows half-width/full-width key action to one press and one release of evdev 41. [Input statistics](guide/remote-desktop.md) establish counts only. If the send counts match, check which key reaches the target Seat before deciding where to fix the issue.
- Core owns the assignment and [lock scope](#screen-lock). WL routes a virtual keyboard using its creation Seat and the current assignment. Never redeliver keys consumed by the IME. Deliver unhandled keys once to the original Seat’s focused target.
- An independent Viewport can receive unhandled IME keys during physical lock. For a single-Seat application, send each returned key once to its actual keyboard. Reject returns after detachment.
- Compare the same connection before, during and after physical lock. For Wayland, check the input method grab, virtual keyboard return and application delivery separately. The Fcitx5 D-Bus path in Konsole need not return events through a virtual keyboard. Keep input text and general keystroke history out of diagnostics.

### Connections using one Seat for input

For each connection, WL counts the distinct Seats with live `wl_keyboard` and `wl_pointer` objects separately. Binding `wl_seat` alone does not count. Redirect only the device type used on a single Seat. For example, if a client requests all keyboards and one pointer, keys still go to the source keyboard. If each type has a different sole Seat, keep native delivery for both.

For clients that request devices on every Seat but listen to just one, [`single_seat_apps`](guide/settings.md#single-seat-apps) exposes only the primary seat. This does not change the input source or grant permissions.

| Target | Input source |
|---|---|
| Ordinary Window | Clicks, directional focus, WMC and restore use the same handoff check. Do not take control during a grab or while the owner holds a button or key. Never replay a rejected click. Hover and scrolling alone never switch control. |
| Layer with an owner Seat | Use the owner of the dedicated connection managed by Core. For [WMC](wmc.md#panel), use the launching Seat from the first keyboard focus. Other Seats cannot claim the Layer by clicking. |
| Unowned Layer or session lock | Keep normal per-Seat delivery. Neither Overlay placement nor exclusive keyboard mode grants ownership. |

- Limit a dedicated panel connection to one owner Seat and target Viewport. At launch, Core records the owner Seat and output on the connection and passes it to the child through `WAYLAND_SOCKET`. Client-supplied names and output choices confer no authority. Exclude the Layer from focus and hit testing for other Seats so they can continue using the same Viewport.
- Advertise only the owner's `wl_seat` on the dedicated connection. Bind Smithay’s actual Seat so keyboard, pointer, text input and clipboard use the same Seat regardless of the order devices are created.
- Each Seat remembers its Window ID behind a Layer. When a Window is hidden or disappears, only Seats that had selected it choose a successor. Automatic selection cannot take a single-Seat connection away from another focused Seat.
- Mapping the Layer and creating devices can occur in either order. Once both are ready and the Layer has focus, deliver `enter` and modifier state before the first key. On handoff send `leave` on the old route first. Deliver key, modifier and pointer events only once.
- Keep focus, pressed state, grabs, serials, IME and clipboard authorization on the source Seat. Resolve Seat references returned by the client using the same connection's mapping. Leave other connections and the physical lock screen unaffected.
- For a forwarded pointer, validate `set_cursor` and `set_shape` against the current `enter` serial, connection and destination Seat. Update only the source Seat’s cursor. Xwayland cursor images use this path so their frame callbacks complete when drawn.
- Reevaluate delivery when devices appear or disappear. Keep the source across Viewport changes. Returning a pooled Seat cancels pending gestures and clears modifier locks and routes. Close the panel if its owner loses the assignment or authorization. Never transfer it to another Seat.

### Input Hit Testing

Resolve movement between physical displays using [physical display arrangement](outputs.md#physical-display-arrangement). Within an output, Core hit-tests using the WM's logical Layout and WL's committed SurfaceTree.

```text
Output Position
    → World Position (target viewport)
    → Window Position (target rect)
    → Surface-local Position
    → Input Region Test
```

- Search in reverse draw order.
- Use target placements of Windows and Viewports for clicks, focus changes, boundary detection, and grid operations. Do not use intermediate interpolated rectangles for hit testing. For example, a moving Window can be clicked at its destination. Its visible remainder at the departure position is not newly hit-testable.
- Continue respecting Surface input regions, placement of committed Content, and existing Grabs. Shader visual effects alone do not enlarge an input region.
- Distinguish handling of decorations, Popups, Subsurfaces, Input Regions, and Cursors.
- WM operation decisions do not override Protocol Grab or Serial rules.

### Detaching and reattaching tabs

Applications using [`xdg-toplevel-drag-v1`](wayland-api.md#xdg-toplevel-drag-v1) reserve an unused data source before `wl_data_device.start_drag`. They can attach an existing window before starting the drag or attach a new window for a detached tab during the drag.

- The [Wayland adapter](../../crates/axial-wl/src/wayland/drag.rs) checks the Seat, press serial and origin Surface. Smithay handles the data transfer and determines whether the target accepts the drop.
- When forwarding input to a connection with a single pointer, the source Seat still owns the grab and moves the window. The drop target receives events on the `wl_data_device` that matches its pointer.
- Once the window is mapped, the WM aligns the point specified relative to the top left of its geometry with the pointer, accounting for Viewport scale and grid spacing. Only the initiating Seat skips the moving window and its child Surfaces when looking for a drop target.
- Unmapping or destroying the window detaches it. Call `attach` again to detach another tab during the same drag.
- Releasing the button over the desktop or another location with no data recipient still completes the window move. Axial sends `dnd_drop_performed` followed by `cancelled` for the rejected data transfer. If the operation itself is interrupted, for example by a Seat reset, Axial sends only `cancelled` and the application restores the tab.

## Session and Shell

- Give applications and Shell the same Wayland destination and IME settings. Do not inherit the parent's X11 connection, fixed Wayland FD, launch token, or CLI connection to another Window. Use the user's home directory, application settings, and authentication state. Do not move or delete an existing separate profile.
- With `xwayland: true`, launch one Xwayland per session and pass `DISPLAY` to apps and the private D-Bus. The [built-in XWM](xwayland.md) exposes a single fixed display. Keep the Wayland session running on startup failure or disconnection.
- Shortcut launches get a fresh `XDG_ACTIVATION_TOKEN` for the invoking Seat. A valid token received before the first map identifies the Seat for initial placement and focus. Activating an already mapped Window navigates the camera.
- Prefer the input Seat of a parent Window when present. Identify the launcher using recent input to the Wayland client PID or its ancestors and live child processes started by the WM. Process ancestry grants no Shell privileges.
- Input from the last five seconds can identify a launcher across focus changes. This does not extend the validity of input serials.
- If the launcher cannot be traced, use a single Seat that launched a shortcut process or interacted with a trusted Shell Layer within the last five seconds. Consume that placement hint once. When ambiguous or unknown, use the primary Seat. Clear launch associations when the Seat is detached.
- YAML `shell` is the argv executed at session startup. Manage its child process using the same path as normal Window startup. Keep the session running after the Shell exits.
- Authorize a Shell connection when the peer PID matches the launched Shell or belongs to a direct child whose executable matches an entry in `shell_helpers` at startup. Compare device and inode numbers. Grandchildren and independently started instances receive no privileges.
- Match `clipboard_helpers` by executable device and inode recorded at startup. Clipboard providers can outlive their caller, so their parent PID is irrelevant. Only grant the additional `ext-data-control-v1` and `wlr-data-control` interfaces. The Shell owns history.
- Composite in this order: `zwlr_layer_shell_v1` Background, Bottom, normal Windows, Top, Overlay. Pin Layers to output coordinates. Do not apply WM camera movement or zoom. Hit-test in reverse draw order.
- Expose Viewports added when RD connects as `wl_output`s to the Shell and composite Layers created by the Shell on those outputs. As with physical displays, notify per output when drawn Surfaces and Windows enter or leave. If the Shell binds an output after its first draw, notify it of Windows currently visible then.
- Initial placement, maximization and fullscreen follow the [Window placement rules](wm.md#window). For requests without a Seat, prefer the focused Seat that most recently delivered input to the target. Respect keyboard-interactive requests and existing Grabs.

## Window Operations from the Shell

Expose `zwlr_foreign_toplevel_manager_v1` v1 to authorized Shell connections. General Clients use `ext_foreign_toplevel_list_v1` to list Windows. Handles are valid only while mapped.

Apply Activate to the requested Seat's operation target. Reject it if that Seat is unassigned, the target is locked, a Grab is active, or an exclusive Layer is displayed. If the target is minimized, restore it, raise it, and focus it. As with [WMC `move`](wmc.md), preserve the Window’s World rectangle, including when maximized or fullscreen. Animate the camera only as far as needed to show the Window in the full Viewport, including space reserved for panels. Unminimizing alone does not change focus.

Some Shells bind every Seat and may request Activate for a Seat that has received no input. If the specified Seat has neither pointer nor keyboard on that connection, use a click only when a click received by a Layer on the same connection within the last 5 seconds uniquely identifies a Seat. Do not forward input events to another Seat.

In Noctalia 5.7.0, set `show_all_outputs = true` in taskbar widget settings to list Windows that are off-screen or minimized. This version obtains only the first Seat's pointer, so clicking the bar with additional Seats requires multi-Seat support in the Shell.

## Screen Lock

Use [ext-session-lock-v1](https://wayland.app/protocols/ext-session-lock-v1), leaving authentication and lock-screen UI to an external Client. Axial's lock scope is limited to Viewports associated with physical displays and their Seats. World is not separated.

Each trusted IME virtual keyboard belongs to its creation Seat. While locked, only a Seat currently assigned to an independent Viewport may forward keys and modifiers. Detaching revokes that permission.

- Stop normal input and external capture for physical displays, and terminate existing streams. Cover every physical output, including additional outputs, with an opaque solid color if it has no lock Surface. Notify `locked` only after all physical displays confirm the transition.
- While locked, exclude physical displays from external listings and reject named capture, Seat assignment, and external input for them.
- Continue creating, capturing, and providing Shell and Seat input for independent Viewports. Continue individual Window capture for authorized Portals. Do not include the lock screen or local cursors while locked.
- Keep the screen locked if the lock Client exits unexpectedly.

## Idle Notifications and Inhibition

Use [ext-idle-notify-v1](https://wayland.app/protocols/ext-idle-notify-v1) for Shell auto-lock and display power-off. Determine input activity per target Seat. Use [idle-inhibit-unstable-v1](https://wayland.app/protocols/idle-inhibit-unstable-v1) to inhibit automatic actions such as display power-off during video playback, only while the target Surface is visible. Remove inhibition when fully occluded. Keep this visibility check independent of rendering-skipping optimizations. Do not apply inhibition to `get_input_idle_notification`, which observes input only, or to manual lock requests.

## Local Seats and capture

- Because some GUIs detect Seats only at startup, expose `preallocated_seats` reserve wl_seats before launching the Shell. Keep their Wayland IDs fixed. Assign user names and input destinations at runtime. Return them on disconnect. The reserved count controls only the number of input Seats that can be lent concurrently.
- When at least one reserve Seat exists (default 16), open `$XDG_RUNTIME_DIR/axial-pool.sock`. Use a private, user-owned XDG_RUNTIME_DIR shared only within the same user.
- Separate Wayland Keyboard, Pointer, Focus, Grab, Serial, pressed keys/buttons, and cursor for each Seat. Release pressed inputs on disconnect. Do not accept input from the physical Seat's capture connection.
- Allow one connection and one outstanding request per Seat. Wait for I/O on the connection side and pass only commands and response destinations to the EventLoop. Give both continuous capture requests and normal rendering an opportunity to run.
- [Control](api/control.md) defines operations and data formats. [Stability](api.md) is specified per interface.

### Separate cursor capture

Call `create_pointer_cursor_session` with an authorized [capture source](wayland-api.md#ext-image-capture-source-v1) and the `wl_pointer` to track. The `ext_image_copy_capture_cursor_session_v1` object reports visibility through `enter` and `leave` and coordinates within the source through `position`. Motion alone sends no new image.

Use `get_capture_session` to receive the cursor image with transparency in ARGB8888 SHM. The `hotspot` event identifies the reference point in the image delivered by the next `ready` event. Calling `get_capture_session` twice on the same cursor session raises `duplicate_session`. If the source disappears, the image session receives `stopped`.
