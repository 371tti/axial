# Axial Architecture Specification

[日本語](../jp/architecture.md)

Axial is a Vulkan-based Wayland compositor that places Windows in one World and composites the necessary region for each Viewport. Physical displays and external buffers use the same placement, input hit-testing, and compositing. Each Seat tracks its target Viewport and focused Window separately.

This document describes the agreed target design. See the [user guide](guide.md) for current usage, the [Wayland API support table](wayland-api.md) for implemented features, and the [task list](../../todo.md#対応順) for implementation order and unfinished work.

## Specifications by Area

| Topic | Reference |
|---|---|
| Window placement, grids, and concurrent interaction | [World and Rect](wm.md) · [Seat](wm.md#seat-and-layout) · [Arrow-key operations](wm.md#arrow-key-operations) · [Swap](wm.md#swap) |
| Find, move, and invoke by command | [WMC](wmc.md) · [Completion](wmc.md#wmc-search-and-completion) · [Execution](wmc.md#wmc-placement-and-execution) |
| App and Shell interaction and input | [Wayland and input](wayland.md) · [Input hit-testing](wayland.md#input-hit-testing) · [Screen lock](wayland.md#screen-lock) |
| Importing client images and safe reuse | [DMA-BUF](buffers.md#linux-dma-buf) · [SHM](buffers.md#shm) · [GPU synchronization](buffers.md#gpu-synchronization-and-lifetime) |
| Composite rectangles and render movement or transformations | [Rendering](rendering.md) · [Animation](rendering.md#animation) · [Color and alpha](rendering.md#color--alpha) |
| Physical display and external image capture | [Outputs and KMS](outputs.md) · [Physical display layout](outputs.md#physical-display-arrangement) · [Screen capture](outputs.md#capture-and-headless) |
| When to render and notify apps | [Rendering demand](frames.md) · [Frame Callback](frames.md#frame-callback) · [Presentation time](frames.md#presentation-feedback) · [Metrics](frames.md#per-viewport-rendering-metrics) |
| Remote login and control | [RD](remote-desktop.md) · [Viewport selection and disconnection](remote-desktop.md#rd-viewport-selection-and-disconnection) · [AV1 video](remote-desktop.md#rd-video-pipeline) |
| Observe and control a Viewport from an AI host | [axial-mcp](axial-mcp.md) |
| What to verify after changes | [Verification phases and acceptance criteria](validation.md) · [Real-device verification](guide/testing.md#display-verification-from-a-tty) |

## Responsibilities and Data Flow

Axis-aligned rectangles are the basic unit, composited with the GPU Graphics Pipeline and fixed-function operations. WM defines placement, interaction, and visual representation.

| Crate | Responsibility |
|---|---|
| `axial-renderer` | GPU resources, textures, shaders, rendering, GPU synchronization |
| `axial-wl` | Wayland Protocol, Surfaces, input, sessions, DRM/KMS |
| `axial-core` | EventLoop, WM API, render input generation, coordination of rendering and presentation |
| `axial-wm` | Layout, Interaction, Camera, Animation, Policy |
| `axial-management` | World snapshots, placement requests, IPC format and validation |
| `axial-wmc` | UI-independent search and completion, parsing, placement calculation, execution requests |
| `axial-wmc-ui` | Separate-process Wayland input panel and placement preview |
| `axial-desktop` | Local Viewport access, Wayland transfer and Seat input shared by RD and MCP |
| `axial-mcp` | Separate stdio server launched by an MCP host for screen observation, input, camera control and window management |
| `axial-rd-server` / `axial-rd-client` | Remote connections, input transport, video encoding and decoding |
| `axial-rd-protocol` | Communication format shared by RD server and client |
| `axial-rd-video` | AV1 encoding and decoding, color conversion and presentation. Vulkan Video on Linux. D3D11 Video and DXGI on the Windows client |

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

## Configuration Reload

Use inotify to detect saved `config.yaml` replacement in the same directory. SIGHUP reloads the same file. Core coalesces events and applies configuration when all keys and buttons on all Seats are released. Preserve startup overrides from CLI and environment variables.

- The runtime-changeable settings are `theme`, `shortcuts`, `terminal`, `initial_size`, `animation`, and `thumbnail_fps`. Update assignments for all Seats at once. Changing animation settings completes ongoing transitions at their target Rects.
- `keyboard`, `ime`, `grid`, `rotations`, `decorations`, `shaders`, `preallocated_seats`, `shell`, `shell_helpers`, `clipboard_helpers`, `xwayland`, `capture`, and `rd_server` are fixed at startup. If any of these change, or if the configuration is invalid, skip applying the entire file and record the reason.
- Log the changed keys relative to the last applied settings, no changes, or the reason for failure. Report the same outcome asynchronously through desktop notifications. Keep the previous label style and warn if loading WMC styles fails. Never block the event loop on the notification service.
- Preserve Windows, Viewports, focus, and connected Seats. WMC UI settings continue to be read when the panel starts.

<a id="reload-plan"></a>
### Partial reload design (#76, planned)

1. The configuration owner compares against effective values only. Apply the same overrides and validation as startup to the whole candidate. Invalid settings leave all state intact.
2. Separate live changes from changes requiring restart. Start with the six runtime settings above. Defer changes that depend on pending restart values together with their dependencies.
3. Once all inputs are released, Core applies the prepared changes to all Seats together. Keep the previous state on preparation failure. On success, update the comparison baseline only for applied fields.
4. Report applied and pending fields separately. For example, editing `theme` and `grid` applies only `theme`. Saving again keeps `grid` pending until it is reverted to its effective value or applied at restart.

Extend live reload to `keyboard` repeat settings, then keymaps, then `shaders`. Keep all Seats and WM repeat handling consistent. Detect shader content changes at the same path on reload. Switch only after preparing the new pipelines, and retain old resources until the GPU finishes using them.

## Scope

The compositor assumes a single GPU, a single Graphics Queue, and at most one GPU submission in flight. Multiple physical outputs are supported on the same DRM card. Headless has one output. The number of Viewports is independent of the number of spare Seats. Client buffers support SHM, Linux DMA-BUF, and Single Pixel.

These restrictions apply to the compositor itself. The separate-process [RD video pipeline](remote-desktop.md#rd-video-pipeline) uses its own Vulkan device and video Queue.

### Unsupported and Excluded Features

- Explicit Sync Protocol
- Physical outputs spanning multiple GPUs
- Fractional Scaling Protocol
- FIFO / Commit Timing Protocol / built-in X11 window management ([handled by Satellite](wayland.md#session-and-shell))
- Direct Scanout / Hardware Overlay / Hardware Cursor
- Partial uploads using intra-surface damage / rendering Occlusion Culling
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
