# Axial Architecture Specification

[日本語](../jp/architecture.md) · [Docs](../README.md)

Axial is a Vulkan-based Wayland compositor that places Windows in one World and composites the necessary region for each Viewport. Physical displays and external buffers use the same placement, input hit-testing, and compositing. Each Seat tracks its target Viewport and focused Window separately.

This document describes the agreed target design. See the [user guide](guide.md) for current usage, [APIs and stability](api.md) and the [Wayland API support table](wayland-api.md) for integrations, and the [task list](../../todo.md#対応順) for implementation order and unfinished work.

[Core and Runtime responsibilities](design/README.md) describes request handling, frame ownership and when each target advances its damage history.

## Specifications by Area

| Topic | Reference |
|---|---|
| Window placement, grids, and concurrent interaction | [World and Rect](wm.md) · [Seat](wm.md#seat-and-layout) · [Arrow-key operations](wm.md#arrow-key-operations) · [Swap](wm.md#swap) |
| Find, move, and invoke by command | [WMC](wmc.md) · [Expanding panel](wmc.md#panel) · [Completion](wmc.md#wmc-search-and-completion) · [Execution](wmc.md#wmc-placement-and-execution) |
| App and Shell interaction and input | [Wayland and input](wayland.md) · [Single-Seat routing](wayland.md#connections-using-one-seat-for-input) · [Input hit-testing](wayland.md#input-hit-testing) · [Screen lock](wayland.md#screen-lock) |
| Importing client images and safe reuse | [DMA-BUF](buffers.md#linux-dma-buf) · [SHM](buffers.md#shm) · [GPU synchronization](buffers.md#gpu-synchronization-and-lifetime) |
| Composite rectangles and render movement or transformations | [Rendering](rendering.md) · [Animation](rendering.md#animation) · [Color and alpha](rendering.md#color--alpha) |
| Physical display and external image capture | [Outputs and KMS](outputs.md) · [Physical display layout](outputs.md#physical-display-arrangement) · [Screen capture](outputs.md#capture-and-headless) |
| When to render and notify apps | [Rendering demand](frames.md) · [Frame Callback](frames.md#frame-callback) · [Presentation time](frames.md#presentation-feedback) · [Metrics](frames.md#per-viewport-rendering-metrics) |
| Remote login and control | [RD](remote-desktop.md) · [Viewport selection and disconnection](remote-desktop.md#rd-viewport-selection-and-disconnection) · [AV1 video](remote-desktop.md#rd-video-pipeline) |
| Observe and control a Viewport from an AI host | [axial-mcp](axial-mcp.md) |
| What to verify after changes | [Verification phases and acceptance criteria](validation.md) · [Real-device verification](guide/testing.md#display-verification-from-a-tty) |
| Evaluate performance changes | [Decision criteria](rendering-optimization.md) · [Damage benchmarks](damage-benchmarks.md) · [RD performance](rd-performance.md) |

## Responsibilities and Data Flow

Axis-aligned rectangles are the basic unit, composited with the GPU Graphics Pipeline and fixed-function operations. WM defines placement, interaction, and visual representation.

| Crate | Responsibility |
|---|---|
| `axial-renderer` | GPU resources, textures, shaders, rendering, GPU synchronization |
| `axial-wl` | Wayland Protocol, Surfaces, input, sessions, DRM/KMS |
| `axial-core` | EventLoop, WM API, render input generation, coordination of rendering and presentation |
| `axial-wm` | Layout, Interaction, Camera, Animation, Policy |
| `axial-management` | World snapshots, placement requests, IPC format and validation |
| `axial-config` | Shared settings types, shortcut parsing and loading `config.yaml` and `wmc.yaml` |
| `axial-management::command` | UI-independent search and completion, parsing, placement calculation, execution requests |
| `axial-ui` | Separate-process Wayland command panel, placement preview, Info and Settings pages |
| `axial-desktop` | Local Viewport access, Wayland transfer and Seat input shared by RD and MCP |
| `axial-mcp` | Separate stdio server launched by an MCP host for screen observation, input, camera control and window management |
| `axial-rd-server` / `axial-rd-client` | Remote connections, input transport, video encoding and decoding |
| `axial-rd-android` / `android/app` | JNI bridge to the shared RD transport, Android controls and MediaCodec playback |
| `axial-rd` | Shared protocol, AV1 encoding and decoding, color conversion and presentation. Vulkan Video on Linux, D3D11 Video and DXGI on Windows |

`axial settings` and `axial info` launch `axial-ui` from the same directory. Settings invokes the compositor executable only to enumerate GPUs and outputs or validate a pending edit. Before replacing the configuration file, it runs `--check-config` on the temporary file.

Renderer and WL do not depend on one another. Renderer is independently usable. Core integrates both and serves as the runtime library for WM development.

Core passes required values, FDs, and IDs across boundaries. Do not add a generic Backend Interface or extra crate solely to pass these values.

```text
WM Layout ──────────────┐
WL SurfaceTree ─────────┼─ Core: DrawList ─ Renderer ─┬─ KMS
Core Surface Texture ───┘                            └─ External buffer
```

## State Ownership

| State | Owner |
|---|---|
| Protocol State / SurfaceTree / Window Role | WL / Smithay |
| Protocol Pending State | WL / Smithay |
| Seat / Focus / Grab / Output | WL |
| DRM Framebuffer / KMS use state | WL |
| Window Rect / Order / Viewport Rect / Animation | WM |
| Mapping between Surface and current Texture | Core |
| Rendering demand / submission-to-presentation mapping | Core |
| Texture / Pipeline / RenderTarget / GPU Submission | Renderer |

## Design Invariants

When existing structure makes correctness difficult to verify, redesign around responsibilities and state ownership. [RD](remote-desktop.md) completely replaces the server, client, and communication protocol. It does not preserve compatibility with the old RD. Viewport capture, Seat input, and Shell use the compositor's shared mechanisms.

1. Give each state a single owner. Update logical state in one event loop. Do not introduce shared mutable state, global generation tracking, or chains of notifications.
2. Generate a DrawList only when needed, after all related changes are committed. Do not accumulate persistent snapshots of the entire Scene or frames waiting to be rendered.
3. Confirm the end of use separately for client buffers, GPU work, and display. Do not modify, destroy, or reuse a resource while it is in use.
4. Honor Wayland and Vulkan contracts. Do not add copies, waits, intermediate representations, or generic mechanisms without a real requirement.

## Login sessions

[greetd](https://man.archlinux.org/man/greetd.5.en) owns authentication and user switching. Axial under a dedicated UID launches the [login UI](guide/greeter.md), which talks directly to greetd. The [login session](../../src/runtime/greeter.rs) owns the UI and RD child processes directly. Only desktop sessions manage application launches and reload settings. Even on UI failure, Runtime drains submitted frames before reaping the RD server and releasing KMS. The user session starts in a separate process with its own World, seats, connections and settings.

Runtime ends streaming before delivering the first physical key or button press. When an RD client that sent input disconnects, Runtime ends that UI instance. The RD server limits streaming to one connection including viewers. Runtime checks the peer PID and the target viewport generation. Suspending the VT stops RD and revokes permission for queued input.

## Configuration Reload

Use inotify to detect saved `config.yaml` replacement in the same directory. SIGHUP reloads the same file. Core coalesces events and applies configuration when all keys and buttons on all Seats are released. Preserve startup overrides from CLI and environment variables.

### Application shortcuts and key recording

On the private D-Bus, `xdg-desktop-portal` identifies the application. The runtime implements the [GlobalShortcuts backend](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.GlobalShortcuts.html) and accepts requests only from the current owner of the desktop portal name. It opens one permission dialog at a time. `axial-config` validates grants alongside existing bindings. The runtime reports success after the keymap takes effect.

The runtime builds a dispatch table from approved actions, open app sessions and current seat names. Assigning or releasing an RD or MCP slot also refreshes the table. A press fixes the recipients. When several seats hold the same action, only the final release deactivates it.

The private `axial_settings_v1` interface records one combination on the seat whose recent interaction and keyboard focus both match the settings process. Version 3 sends the timeout in `started` and each press in `recording_key` only to the connection that started recording. The editor displays these events and uses only the final `recorded` combination for edits. Cancelling preserves the previous value. The permission dialog and configuration loader share the same conflict checks in `axial-config`.

### Settings previews

Expose the private Wayland interface `axial_settings_v1` only to the `axial-ui` executable identified alongside Axial at startup. When the edited file matches the running session, report whether capture started enabled and which connectors take their timing from that file.

Allow one preview per session. The Wayland adapter owns the binding and the 15-second deadline. Only that binding can confirm. Restore on cancellation, expiry, disconnect, session lock or an output topology change. The adapter saves [display layouts](outputs.md#physical-display-arrangement). Settings keeps timing edits separate from autosave and sends them in a sealed file descriptor. The runtime retains the original values while trying timing changes for matching connectors, app rules and the fixed margin. Once Axial accepts confirmation, Settings validates and replaces `config.yaml`. The runtime reloads the saved file. An external reload takes the same path and restores the original timing if loading fails.

<a id="reload-plan"></a>
### Partial reload

Apply startup overrides and validation to the entire file and compare it with the running configuration. Keep the previous settings if preparation fails. Only applied changes update the baseline for the next comparison.

- Keep existing windows and focus when applying [live settings](guide/settings.md#session-settings). Finish active transitions at their target Rects when animation settings change.
- The session sets `capture` at startup. With capture enabled, stopping [RD](remote-desktop.md) or changing its listen address disconnects clients of the managed server. Disabling [MCP](axial-mcp.md) releases its capture connections and seats. Keep viewports that still have other users.
- Update keymaps and repeat settings on every Seat together with WM repeat handling. Compare recompiled shaders even when paths stay the same. Switch to the prepared pipelines once the GPU finishes its work.
- Other settings take effect at restart. Saving `theme` and `grid` together applies `theme` and keeps `grid` pending across saves. Reverting it to the running value clears the pending change.
- Log the applied and pending fields, unchanged status, or failure reason and send an asynchronous desktop notification. If the label style in `wmc.yaml` fails to load, keep the previous style and warn. WMC reads UI settings when the panel opens.

## Scope

The compositor assumes a single rendering GPU, a single Graphics Queue, and at most one GPU submission in flight. Each physical output has its own transfer path. [Simultaneous output on multiple cards](outputs.md#simultaneous-output-on-multiple-cards) is experimental. Headless has one output. The number of Viewports is independent of the number of spare Seats. Client buffers support SHM, Linux DMA-BUF, and Single Pixel.

These restrictions apply to the compositor itself. The separate-process [RD video pipeline](remote-desktop.md#rd-video-pipeline) uses its own Vulkan device and video Queue.

[Explicit Sync](buffers.md#explicit-sync) is available for client DMA-BUFs on supported devices. Other surfaces retain implicit synchronization.

The experimental [built-in XWM](xwayland.md) manages X11 applications on the system Xwayland server.

### Unsupported and Excluded Features

- Legacy synchronization protocol `linux-explicit-synchronization-unstable-v1`
- Fractional Scaling Protocol
- FIFO / Commit Timing Protocol
- Direct Scanout / Hardware Overlay / Hardware Cursor
- Compute compositing / HDR / ICC Profile / wide gamut
- Bindless / large-scale Instancing / Texture Atlas
- Generic WM operation IPC / GPU Device Recovery
- Persistent Scene / ECS / generic SceneGraph / RenderGraph
- Generic Transaction / Frame Queue / Resource Hazard Engine

Do not create placeholders, Traits, Registries, or settings for unsupported features.

## References

During implementation, verify the selected Smithay version, target Vulkan Driver, and Linux DRM/KMS specifications.

- [Wayland Protocol Specification](https://wayland.freedesktop.org/docs/html/apa.html)
- [Smithay — Wayland Compositor](https://docs.rs/smithay/latest/smithay/wayland/compositor/)
- [Smithay — DRM Backend](https://smithay.github.io/smithay/smithay/backend/drm/index.html)
- [Vulkan Specification — Synchronization and Cache Control](https://docs.vulkan.org/spec/latest/chapters/synchronization.html)
- [Vulkan Specification — Additional Capabilities](https://docs.vulkan.org/spec/latest/chapters/capabilities.html)
- [Linux DRM/KMS Documentation](https://docs.kernel.org/gpu/drm-kms.html)
