# State ownership and execution order

[日本語](../../jp/development/architecture.md) · [Contents](../index.md)

The [runtime](../../../src/runtime.rs) event loop serializes changes to the [world](../concepts/world.md). Input, GPU completion and display flips can progress independently. When adding an operation, identify which state changes and when that change can become final.

## Code boundaries

| Component | State and decisions |
|---|---|
| [axial-core](../../../crates/axial-core/src/lib.rs) | Value types for geometry, input and drawing. Computes visibility and damage without Wayland objects or GPU handles. |
| [axial-wl](wayland.md) | Smithay surface trees, roles, seats, focus, grabs, serials, output publication and DRM/KMS use. |
| [axial-wm](wm.md) | Window bounds and order, viewport cameras, interactions and animation. Chooses focus targets. WL handles delivery. |
| [Desktop](../../../src/desktop.rs), Runtime | Map window IDs to surfaces and surfaces to current textures. Track demand and match submissions to presentations. |
| [axial-renderer](rendering.md) | Textures, pipelines, targets and resources in use by the GPU. No direct calls to WL. |

Consider a [Control](../api/control.md) request while a viewport is being replaced under the same name.

1. The [socket](../../../src/runtime/control/socket.rs) checks line length and syntax. The event loop receives a typed request and a reply destination. Disconnect is a separate event.
2. At [execution](../../../src/runtime/control.rs), check seat assignment, lock state, target ID and publication generation. Reject a stale generation even when the new target has the same name.
3. The WM borrows the desktop for the call and updates placement. The runtime executes the resulting actions in order and coalesces redraw reasons by output.
4. Select one [runnable job](frames.md) and build its draw list from current placement and applied surfaces. Retain [resources](buffers.md) until GPU completion and [scanout images](outputs.md) until KMS releases them.

[WMC](../reference/wmc.md) shares command definitions across parsing, completion and placement in `axial-management`. Separate [RD](../api/rd.md) and [MCP](../api/mcp.md) processes share capture and input through `axial-desktop`. The RD wire format and video processing live in `axial-rd`.

## Previewing and applying settings

[Reload](../../../src/runtime/live.rs) coalesces writes, replacements and SIGHUP, then waits for keys and buttons to be released on every seat. Validation includes startup overrides. Preparation failure preserves running values. Only applied fields advance the comparison baseline. Saving `theme` and `grid` together and saving again leaves `grid` pending restart. See [application timing by field](../reference/config.md).

The [settings connection](../../../crates/axial-wl/src/wayland/preview.rs) requires a session configuration file and the `axial-ui` executable identified at startup.

- v1 allows one preview per session. WL keeps the previous output layout and the runtime keeps the previous schedule. Only the initiating connection can confirm within 15 seconds. Timeout, cancellation, disconnect, lock or output changes restore the previous state. Pending values stay out of autosave. Confirmation triggers validation, replacement and reload.
- v2 adds virtual seat notifications and shortcut recording. Recent input and focus must both identify the settings UI on that seat. In v3, `started` announces a ten-second limit and `recording_key` updates the preview. Only `recorded` supplies the final value.

[GlobalShortcuts](../../../src/runtime/portal.rs) registrations come from the portal’s current owner on the private bus. Reply after consent and application. Press fixes the recipient. When multiple seats hold the same action, only the final release ends it.

## Scope

One rendering GPU and one graphics queue composite all displays and cursors. Direct scanout, hardware overlays and cursors, HDR, ICC color management and automatic recovery after device loss are out of scope. RD runs separately with its own video device and queues. See [Wayland support](../api/wayland.md) and [X11 constraints](xwayland.md).

## Session boundaries

The [greeter runtime](../../../src/runtime/greeter.rs) owns the UI and RD child processes. It stops streaming before delivering the first physical key or button and invalidates queued input on VT suspension. Even after UI failure, it waits for submitted work and releases RD and KMS. The user session that greetd starts in another process inherits no world, seats, connections or settings.
