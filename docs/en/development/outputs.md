# Output lifetime and capture

[日本語](../../jp/development/outputs.md) · [Contents](../index.md)

Keep **physical arrangement, world cameras and publication lifetime** separate. Moving a display to the left preserves its position in the world. A viewport can survive unplugging under the same name while lock requests and capture access to the old `wl_output` expire.

## Rendering GPU and display paths

[Output selection](../../../src/output.rs) requires every explicitly selected connector to work simultaneously. Automatic selection maximizes usable displays. For ties, try candidates with lower estimated cross-card traffic first, summing width × height × Hz. Further preferences are primary display locality, boot GPU, device type and DRM number. See [settings and overrides](../configuration/displays.md).

The compositor uses one Vulkan 1.3 device and graphics queue. Select a path per connector. Validate both buffers through Vulkan import, DRM registration and layout checks, then test the initial atomic configuration with `TEST_ONLY`. Simultaneous output across cards is experimental and requires GPU sharing.

| Path | Allocation and constraints |
|---|---|
| Same GPU | Draw to output GBM images supporting rendering and scanout with a shared modifier. |
| Direct across GPUs | Allocate a single-plane LINEAR image on the rendering GPU and import via PRIME on the display card. |
| GPU copy across cards | Pair each output LINEAR image with a private composition image and copy just the redrawn physical regions on the GPU. |

Keep cross-card restrictions local to that display. Use driver-reported format and modifier pairs. Check [client image import](buffers.md) and capture writes separately for each intended use.

## What a page flip releases

1. Render into an image free of both [KMS](../../../crates/axial-wl/src/kms.rs) and GPU use. Submit an atomic commit after GPU completion and external ownership release.
2. On acceptance, retain both the queued new image and the current front. The first modeset has no old front.
3. A [flip](../../../src/runtime/presentation.rs) matching both card and CRTC promotes the new image and releases **the displaced image**. A failed commit preserves the old front. If queue ownership is uncertain, stop without reusing the candidate.

On VT switch, stop new physical submissions, drain rendering and flips, then release managed scanout. Elapsed suspension time cannot establish completion. Recheck connector and plane assignments on resume, reconfigure and redraw in full. Device loss is fatal.

## Arrangement and hotplug

[Layout requests](../../../crates/axial-wl/src/wayland/layout.rs) validate all physical displays together. Output events and pointer crossing share rotated logical sizes and top-left positions. Right and down are positive. Positions may be negative. Quarter turns preserve the mode.

- Stale configurations return `cancelled`. Resolution, refresh or scale changes, reflections and disabling return `failed`. A `test` leaves live and saved state untouched. Normal `apply` atomically replaces `$XDG_STATE_HOME/axial/outputs.json` and preserves the live layout on failure. [Preview](architecture.md) defers persistence until confirmation.
- [Disconnect](../../../src/runtime/outputs.rs) unpublishes only the affected output. Its viewport, ID and saved placement survive. Reconnect publishes a fresh output unless the requested rate is unavailable. Adding a card unopened at startup requires a restart.

## Capture repair and damage reporting

[Capture](../../../crates/axial-wl/src/wayland/screencopy.rs) checks access and publication generation and can proceed without an input seat. Individual window capture composites only the window and its children inside its geometry, excludes other windows and ends on unmap.

- `damage` describes source changes since the last `ready`. `damage_buffer` specifies destination repairs, initially the entire buffer. Copy the union and exclude repair-only regions from source damage events.
- SHM requests matching source and cursor policy can share readback. Return an image shared with physical display on its flip and a capture-only image on GPU completion. Advertise writable DMA-BUF pairs only and send `ready` after ownership return and GPU completion.
- Headless skips KMS, VT and libinput. It uses the main output cadence and GPU completion for [presentation](frames.md). Even at identical resolutions, each source owns distinct images and [history](rendering.md).
