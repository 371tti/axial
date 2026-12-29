# Physical Outputs, Screen Capture, and Headless

[日本語](../jp/outputs.md)

[Architecture](architecture.md) · [Viewport and scale](wm.md#viewport-and-scale) · [Frame notifications](frames.md) · [RD](remote-desktop.md)

## Physical Outputs

When registering a physical display, append `-Viewport` to its DRM connector name and use that as the shared name for the Viewport and `wl_output`. For example, `DP-5-Viewport`. Do not use numbering based on detection order.

### Render GPU and display card

Before opening KMS, check Vulkan 1.3, a graphics queue, dynamic rendering, synchronization2, image formats and device limits. Physical outputs also require a DRM node and DMA-BUF import.

#### Selection priority

At startup, `--gpu` overrides `gpu` in the configuration file. An explicit selection limits rendering to the matching DRM device number. If it is unavailable, startup fails with a diagnostic. The display card is selected independently. `--probe` skips the configuration file and checks only the specified display card. Pass `--gpu` with `--probe` to pin the renderer.

Explicit connector requests must all succeed together. Automatic mode tries all connected displays. If no render GPU can drive them all, choose the configuration with the most usable displays. Log rejected paths and their causes.

Try render GPUs in this order. For equal display counts, keep the first successful candidate.

1. Lowest sum of width × height × Hz for displays on other cards. Include all displays in automatic mode or the explicitly named connectors otherwise. This estimates pixel volume for full redraws.
2. A direct connection to a candidate primary display. When no primary is specified, try local connectors first.
3. The render GPU used for boot graphics (PCI `boot_vga=1`).
4. Vulkan device type in order of preference — discrete, integrated, virtual, other, CPU.
5. Lower render GPU DRM device number, then Vulkan enumeration order.

VRAM capacity is for display only. Headless and `--list-gpus` rank render candidates starting at step 3. Try the following paths for each connector.

| Priority | Buffer allocation | Rendering and presentation |
|---|---|---|
| 1. Local direct rendering | Display GBM, `SCANOUT \| RENDERING` | Draw into the display buffer with a shared modifier |
| 2. Cross-GPU direct rendering | Render GBM, `RENDERING` | Render into a LINEAR buffer and import it on the display card via DRM PRIME |
| 3. Cross-GPU copy | Display GBM, `SCANOUT` | Compose on the rendering GPU and copy into a LINEAR buffer on the display card |

Both cross-GPU paths are experimental. The display card can operate without Vulkan. Direct rendering requires PRIME import. The copy path requires GBM on the display side and DMA-BUF import as a transfer destination on the rendering side. Both require explicit single-plane LINEAR support. At startup, import both buffers into Vulkan, register them with DRM, verify the layouts and run atomic `TEST_ONLY`. Report rejected candidates and try the next pair.

For GPU copies, keep one private composition image per display buffer. Transfer only the physical regions redrawn in that submission. The first frame and expired damage history require a full transfer. Normal presentation skips CPU readback and submits to KMS after GPU completion. Choose a path for each new display on the same render GPU. On a mode change, allocate new buffers using that display’s path. Validate [client image imports](buffers.md#linux-dma-buf) separately.

Renderer owns the RenderTarget GPU Resource and GPU-use state. WL owns DRM Framebuffers and KMS-use state. Core coordinates Target ID mappings and usage ordering.

### Capabilities

- Match Vulkan devices to DRM Devices using `VK_EXT_physical_device_drm`.
- Validate common Format / Modifier support across rendering, External Memory Import, and KMS Scanout.
- Retrieve Vulkan External Image Format Capabilities and Plane Layout.
- Set Fourcc, Modifier, Plane, Pitch, and Offset correctly for DRM Framebuffers.
- Do not interpret the internal structure of Modifiers independently.
- Manage FD lifetimes and ownership transfer with RAII.

### Simultaneous output on multiple cards

- Share one World, texture set and Vulkan rendering device. Each card has its own KMS file descriptor and event handling. Check pending page flips per card on VT resume.
- Identify a connector by card and port. Count disconnected ports when checking for duplicate names. Qualify duplicates as `card2-DP-1-Viewport`. See [startup options](guide/settings.md#multiple-physical-outputs).
- Choose formats and modifiers per display. A remote card’s LINEAR constraint does not affect local displays. Release the previous buffer only on the display matching both the card and CRTC of the page flip.
- Simultaneous display across cards still needs hardware verification. CPU transfers for cards that cannot share DMA-BUFs are unsupported.

## Multiple Outputs

The first entry in [`outputs`](guide/settings.md#multiple-physical-outputs) selects the primary display. Each port accepts a refresh rate and World origin. Supplying any display selection argument replaces the entire list.

If the list is empty and `--output`, `--secondary`, and `--hz` are all omitted, detect usable displays on all DRM cards opened at startup and arrange them to the right, starting with local displays. For each display, select a mode by highest pixel count and then highest refresh rate. Explicit connector and frequency selections take precedence.

- Each DRM Connector has its own Output ID, Mode, physical dimensions, Transform, Refresh Rate, Scanout Buffer, and PageFlip state.
- Each physical Output observes the same logical Window space through an independent Viewport. Different Outputs may show the same logical area. Treat overlap as mirrored display. Do not duplicate Window or Texture state.
- Publish one `wl_output` per Output. Enabling, disabling, or changing the Mode of an Output updates only resources owned by that Output and does not stop Scanout on another.
- Apply an Output's Refresh Rate only to its rendering deadline. Do not synchronize Outputs with different periods to one common FrameClock, and do not force rendering on an Output that is waiting.
- Each physical seat starts on the primary display. When its pointer crosses a shared edge in any direction, move the input target to the display touching that point. At an edge with no adjacent display, keep the pointer there. Do not switch displays during a Grab or Mod operation.
- GPU rendering and KMS submission for multiple Outputs have independent per-Output ownership state. A shared Queue serializes Submits, but completion of another Output's PageFlip must not block deadline processing for the target Output.

## Physical Display Arrangement

Use [wlr-output-management-unstable-v1](https://wayland.app/protocols/wlr-output-management-unstable-v1) to read and change the arrangement of physical displays managed by Axial. [Settings](guide/settings.md#multiple-physical-outputs) uses this protocol and checks the serial and display list again before applying edits. Do not include RD-only virtual displays or Headless. Sharing an existing physical display through RD does not change its treatment.

Advertise output management up to v3 and create heads and modes at the version negotiated by each client. On unplug, send `finished` for the mode and then the head. Accept both `release` requests at v3.

- Represent arrangement by each physical display's top-left position and logical dimensions after rotation and scale. Use Wayland's rightward, downward-positive coordinates and allow negative positions. `wl_output`, `xdg-output`, and pointer transitions between displays all use the same arrangement.
- `set_position` changes only the relative positions of physical displays. Preserve World `Viewport.rect`s, Windows, and Seat assignments. Camera panning and zoom do not affect physical display arrangement.
- Accept position changes and rotations of 0, 90, 180 and 270 degrees. Keep the physical Mode and use the rotated logical size for the Viewport, panels, pointer and screen sharing. Reject changes to resolution, refresh rate or scale, mirrored transforms and requests to disable an output. `test` validates without changing arrangement. `apply` applies all displays together. Return `cancelled` if the configuration is stale, or `failed` if it contains unsupported changes, and preserve the existing arrangement.
- On ordinary `apply`, atomically save positions and rotations by output name to `$XDG_STATE_HOME/axial/outputs.json`. Keep entries for disconnected connectors. Restore saved positions at startup and when adding a display. Return `failed` and retain the live layout on write failure. Never save on `test`.
- For a [Settings preview](architecture.md#settings-previews), `apply` retains the old layout and displays the proposed one temporarily. Reject competing layout changes. Save only on confirmation within 15 seconds. Restore the old layout if confirmation never arrives or the write fails.

## Output Hotplug

- In automatic-selection mode, detect new connections on any card opened at startup and place displays without a saved position at the right edge. Adding a GPU requires a restart. With explicit selection, handle only connect/disconnect events for the connectors selected at startup.
- On disconnect, stop physical display output for the target, unpublish its `wl_output`, and close sharing between its panel and physical display. Keep the Viewport and ID.
- On reconnect, select a Mode using startup conditions and publish a new `wl_output`. Retain the configured position for that connector. Do not rearrange other displays by detection order. Keep an output disabled if it cannot meet the requested Hz. Screen sharing requires selection again.
- Retain in-use Buffers until GPU and PageFlip completion are confirmed. Do not reuse them based only on elapsed time if a notification is missing.

## Double Buffering

Each physical Output has two RenderTargets and at most one incomplete PageFlip.

```text
Available → Rendering → Ready → Queued → ScanningOut
    ↑                                          │
    └────── Replaced by a completed flip ──────┘
```

This diagram describes the lifecycle. Do not create a unified State Registry that duplicates GPU and KMS state.

- Use a valid rendered Target for the initial Modeset. There may be no old Front on first use.
- Select for rendering only a Target unused by both GPU and KMS.
- Perform Atomic KMS Commit only after GPU completion and external ownership release are confirmed.
- On successful Commit, mark the new Target Queued and keep the old Front ScanningOut.
- On PageFlip completion, make the new Target the Front and the replaced old Front reusable.
- On KMS Commit failure, preserve the old Front. Reuse the new Target only after confirming it was not Queued.
- If KMS usage is unknown, do not reuse the Target. Transition to a safe stop.
- Use Atomic Test Commit for initial configuration and Mode setup.

Do not introduce KMS submission before GPU completion, extra Scanout Buffers, Direct Scanout, Hardware Overlay, or Hardware Cursor in the initial implementation.

## Capture and Headless

### Internal Viewport Capture Interface

Core provides common capture processing for physical and virtual displays. The public-facing layer checks permission, resolves the target to a Viewport ID, and resolves the destination to a validated Buffer. Video capture does not require Seat assignment. Input authorization, Viewport creation/destruction, and video encoding are outside this interface.

- Each request supplies a target Viewport, whether to include the cursor, and a destination. Core uses the normal composition path and does not handle Wayland objects, RD connections, or slot numbers.
- Notify completion asynchronously with frame information once the destination can be read. Return failures and target disappearance to the requester. Do not block normal rendering or input while capture is pending. On disconnect, retain Buffers in use by the GPU until completion.

Prefer the existing [ext-image-capture-source-v1](https://wayland.app/protocols/ext-image-capture-source-v1) and [ext-image-copy-capture-v1](https://wayland.app/protocols/ext-image-copy-capture-v1) for external access. Select a capture source from permitted `wl_output`s and copy to a client-provided `wl_buffer`. For DMA-BUF, advertise only writable Format/Modifier pairs. Do not add a custom protocol for the same capability.

[Separate cursor capture](wayland.md#separate-cursor-capture) projects the actual input coordinates even across Viewports. Images use premultiplied ARGB8888 SHM. Delivery pauses while the cursor is hidden or outside the source. RD continues to embed cursors in video. MCP excludes them from observations.

Scheduling and submission share the [capture selection rules](../../crates/axial-wl/src/wayland/screencopy.rs). A CPU readback with the same cursors as a physical display can share its composition. For a separate image, select the oldest eligible request per source. SHM requires a free readback slot. DMA-BUF can proceed while that slot is busy. Only requests with the same cursor setting can share pixels.

With `--screencopy`, `/usr/bin/grim` on the regular socket sees `wlr-screencopy` v1 and unlocked physical outputs at their logical positions for combined screenshots. Exclude independent Viewports and individual Windows.

Single-viewport capture connections also expose `wlr-screencopy` v1 for screenshots. Clip requested regions to the viewport and copy to XRGB8888 SHM with optional cursors. Check the source generation so earlier requests cannot survive a physical screen lock or disconnection. The portal uses the ext protocols for both output and window capture.

Use `ext_foreign_toplevel_image_capture_source_manager_v1` for per-Window capture. Use the authorized Toplevel itself as the source and do not mix in overlapping Windows. Expose it only to authorized Portals. Composite the body and Subsurfaces within Window Geometry, and notify the capture destination of dimension changes. End capture on unmap. Share the transfer path with Viewport capture. Since an individual Window is not tied to a physical output, it remains capturable during [screen lock](wayland.md#screen-lock).

For a region capture, map the logical rectangle through the output rotation and read back only those pixels from the GPU. Simultaneous SHM requests for the same source and cursor mode share a readback. Write only the intersection with each requested crop.

Each continuous capture session records the Content generation and, when requested, the Cursor generation last delivered with `ready`. Report subsequent changes as source `damage`. The client uses `damage_buffer` to report accumulated changes since each destination was last used, including the entire buffer on first use. Exclude destination-only repairs from source damage events. Apply the composition merge rules to both sets of changes to produce disjoint rectangles. One command packs these into a readback buffer for SHM or copies them to the corresponding positions in the DMA-BUF image. Copy the entire frame when there is no baseline or the last transfer failed.

### Current Readback and Headless

Distinguish physical Output IDs from virtual Viewport IDs. Accept physical output capture requests in the target's Mode. Return an image shared with a physical display when that Output's PageFlip completes. A cursor-excluded capture-only image is not submitted to the display and is returned on GPU completion. Do not depend on completion ordering between different Outputs.

`render` and `read_region` use the same DrawList and drawing commands. Only when requested, synchronize color attachment writes to transfer reads and transfer the final image before returning ownership to KMS. After Fence completion, readable data consists of a Frame ID and top-to-bottom packed BGRA8. Capture results are composited images and do not indicate physical panel presentation. Return host-copy failures to the capture request. Device Lost remains a fatal session error.

Headless skips KMS, VT and libinput. Explicit Sync uses a DRM render node. It uses the same Wayland server and Vulkan. Use GPU completion as presentation completion and limit continuous updates to the main display's specified Hz. Allocate offscreen images on demand per Viewport or individual Window. Sources keep separate images even at equal resolutions. Replace images on resize or republication and release unused images after GPU completion. Additional images do not change physical output Enter/Leave events or KMS ownership.

Wayland capture destinations support XRGB8888 `wl_shm` and single-plane DMA-BUF. For DMA-BUF, advertise Modifiers supported by both [import](buffers.md#linux-dma-buf) and GPU transfer destinations. For physical and virtual displays alike, copy on the GPU from an upright capture Target. Wait for prior destination reads and writes, and send `ready` only after external ownership is returned and GPU work completes. The next request may remain pending until the display changes.

## Initialization and Error Handling

```text
Initialize → Active ⇄ Paused
Active / Paused → Shutdown
```

Determine Session, GPU, Output, Mode, and Format / Modifier at startup. If the configuration cannot be initialized, exit with a clear cause.

Reserve physical-keyboard Ctrl + Alt + F1–F12 for VT switching. Stop new submissions to physical displays, wait for rendering and submitted PageFlips to complete, release Scanout on every managed CRTC with one blocking Atomic Commit, then request the switch from libseat. During Session Pause, stop local input and new rendering/Commits to physical displays. Release pressed state for the physical Seat while preserving other Seats and Windows. Resume input on return. If there is no incomplete Flip, release currently connected connectors and Planes on managed CRTCs together. Re-query connector state and Plane assignments, then reconfigure and redraw each display. Do not time out PageFlips based on elapsed time during Pause, and do not reuse incomplete Scanout Buffers before actual completion notification.

Allow a finite number of retries for transient KMS errors. If operation cannot continue, stop safely.

Device Lost is fatal and must not be treated as successful GPU Completion. Connector disconnection follows [Output Hotplug](#output-hotplug). On DRM card removal, Session Revocation, or an unrecoverable configuration change, stop new rendering and KMS operations for which permission has been lost.

On shutdown, stop Scanout where possible according to Session rules, and destroy resources according to GPU, KMS, and DRM Framebuffer usage state.

Do not use `vkDeviceWaitIdle` in the normal path. Waiting for GPU completion during normal shutdown is allowed. Do not assume completion unconditionally after Device Lost or permission loss.

Do not introduce automatic Device Recovery, DeviceEpoch, or recovery image backups.
