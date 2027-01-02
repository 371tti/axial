# Compositor architecture

[Contents](../index.md)

All seats in one Axial session share a [world](../concepts/world.md). The [runtime](../../../src/runtime.rs) event loop applies operations in sequence and schedules rendering per output. A placement change, an application’s image update and presentation on a physical display take effect at different times.

## Code boundaries

The arrows show direct internal dependencies of the [compositor](../../../Cargo.toml) in a normal build. Names of libraries omit the `axial-` prefix.

```text
axial    -> wl, wm, renderer, config, core, management
wl       -> core, management
wm       -> core, management, config
renderer -> core
config   -> management
```

`core` defines geometry, input and drawing values and computes visibility. `management` defines management commands and layout plans. WL, WM and the renderer have no dependencies on one another. For example, the WM returns a window ID for a focus change. The runtime resolves the current surface, keeping Wayland object lifetimes out of the WM.

| Owner | Authoritative state |
|---|---|
| [WL](wayland.md) | Applied surface tree state, focus, grabs and serials per seat, lock owner |
| [WM](wm.md) | Target bounds and stacking order, camera per viewport, interaction and animation state |
| [Desktop](../../../src/desktop.rs) | Associations between window IDs and toplevels, surfaces and current textures, outputs and viewports |
| Runtime | Input routes, render demand per output, pending presentations and captures associated with each submission |
| [Renderer](rendering.md) | Vulkan targets, pipelines and resources referenced by submitted work |

## Events and queues

The [event loop](../../../src/runtime.rs) uses `calloop` to wait for input, connections, completion signals or the next deadline. On wake it applies session and lock changes before processing earlier display and GPU completions. It then updates outputs and settings, selects one runnable [render job](frames.md) and flushes client messages.

| Path | Ordering constraint |
|---|---|
| [Wayland and Xwayland](../../../src/runtime/wayland.rs) | The runtime drains `WlEvent` into the desktop, including destruction events generated during the drain, before notifying the WM. Layout sees the whole synchronized tree and excludes windows lost to an import failure. |
| [Control](../../../src/runtime/control/socket.rs) | Each connection checks syntax, queues a typed request with a reply channel and waits. At [execution](../../../src/runtime/control.rs), targeted input must match the seat assignment, viewport ID and publication generation. A locked session rejects input. Stale input cannot reach a replacement viewport with the same name. |
| [GPU completion](../../../crates/axial-renderer/src/completion.rs) | A worker waits on the fence, queues the result and then wakes the loop. Checking the queue at the deadline also catches a completion whose wake signal is still pending. |

### Window resize

1. The WM borrows [`DesktopView`](../../../crates/axial-wm/src/api.rs) for one call, reads size limits and updates the target bounds. `WmResponse` carries the input disposition, ordered actions and a redraw flag.
2. The runtime executes actions such as `Configure` in order. Consecutive changes can share a redraw. An application’s `ack_configure` carries no new pixels, so the updated frame still uses the previous image.
3. When a commit with a new buffer takes effect, the desktop replaces the image. The next render combines the current frame geometry with that image. A submitted job retains the [previous image](buffers.md) until GPU completion.

## Physical presentation and capture

[Desktop](../../../src/desktop.rs) assigns a physical output index or a virtual viewport ID as the capture source when it registers a viewport. [Screen capture](../../../crates/axial-wl/src/wayland/screencopy.rs) ties connection permissions and requests to the source’s publication generation. An old request cannot receive images from a replacement source. A pending frame can still receive damage after its session closes.

The [presentation path](../../../src/runtime/presentation.rs) below shows a physical output with a capture attached. One GPU submission can be in flight globally and one page flip per output. Output B can start rendering while A awaits its flip.

```text
GPU submission        fence          KMS commit          PageFlip
    |------------------>|--------------->|------------------>|
    |   GPU in flight   |                |  flip pending     |
    |                                    |                   +-> presented + capture
    +-> revoked -> discard at fence       +-> revoked -> retire flip only
```

If the session locks after the KMS commit but before the page flip, the runtime cancels presentation feedback and capture for that frame. It removes `Presentation` from `Flip` and keeps `Flip` pending. Unlocking immediately cannot restore the old result. Dropping the flip as well could allow a write to an image [KMS](outputs.md) is still scanning out.

## Previewing and applying settings

Startup and reload share [configuration validation and conversion](../../../src/config.rs). Settings and global shortcut approvals use the same [save routine](../../../crates/axial-config/src/edit.rs). It rejects the write if settings have changed since loading or if the original file changes while the temporary file is being validated.

[Reload](../../../src/runtime/live.rs) waits for all seats to release keys and buttons, input routes to become idle and GPU work to finish. This keeps a press and its release under the same bindings and avoids replacing live shaders. Only [applied fields](../reference/config.md) advance the baseline for the next reload.

The [settings interface](../../../crates/axial-wl/src/wayland/preview.rs) allows one preview per session. Only the initiating connection can confirm it before expiry. WL retains the previous output layout and the runtime retains the previous render schedule for cancellation, timeout or disconnect. WL restores the layout if saving fails. A confirmed schedule stays provisional while the editor replaces the file and the compositor reloads it.

[Shortcut recording](../api/protocols.md#axial-settings-v1) selects the seat that most recently interacted with the editor and still has keyboard focus on the same surface. The editor displays `recording_key` events and saves the result from `recorded`.

## Scope

One GPU and graphics queue composite all outputs and cursors. Direct scanout, hardware overlays and cursors, HDR, ICC color management and automatic recovery after device loss are outside this design.

## Session boundaries

The runtime assigns [client roles](../../../src/runtime/clients.rs) when a Wayland connection opens. It identifies the settings editor by matching the executable’s device number and inode against `axial-ui` at startup. A shell can launch ordinary applications, so only the shell PID and its direct children running registered helpers receive shell privileges.

[GlobalShortcuts](../../../src/runtime/portal.rs) registrations must come from the portal’s current owner on the private bus. A press fixes the recipient. If several seats hold the same action, only the final release ends it.

[RD](../api/rd.md) and [MCP](../api/mcp.md) run in separate processes and request capture and input through `axial-desktop`. The [greeter runtime](../../../src/runtime/greeter.rs) starts its own UI and RD processes and stops streaming before delivering the first physical key or button press. The user session launched by greetd starts with a new world and seats, independent of the greeter’s connections and settings.

### Failure boundaries

| Source | Scope and exit conditions |
|---|---|
| [Wayland requests](../../../crates/axial-wl/src/wayland/) | A protocol violation disconnects the offending client. If the connection stays open, every `new_id` requires an initialized child, even on a request to an unavailable input method. |
| [Xwayland](../../../crates/axial-wl/src/wayland/xwm.rs) | When X11 stops, shell state remains available for destruction callbacks until disconnection. Wayland apps keep running. |
| [Child processes](../../../src/runtime/clients.rs) | Exiting the startup command in `axial -- COMMAND` ends the session. Apps launched later can exit independently. |
| [Event loop](../../../src/runtime.rs) | The first handler error stops processing. Reports identify the failing stage, including dispatch, Wayland state application, output updates, composition and flushing. |
| [GPU submission](../../../src/runtime/submit.rs) and [presentation](../../../src/runtime/presentation.rs) | Retriable operations stop on the third failure. Device loss, a failure to arm completion after submission, or a GPU completion or KMS page flip timeout ends the session to prevent reuse of a busy buffer. |

[Diagnostics](../../../src/diagnostics.rs) keep separate reports for desktop runtime errors and panics. [Match a report to an exit](../troubleshooting/problems.md#unexpected-exit).

[Design principles](principles.md) · [Code map](map.md)
