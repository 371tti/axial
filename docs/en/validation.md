# Verification Items and Acceptance Criteria

[日本語](../jp/validation.md)

[Architecture](architecture.md) · [Verification Procedures](guide/testing.md#verification-without-switching-the-screen) · [Task List](../../todo.md)

## Verification Phases

Phases group verification according to feature dependencies. The current work order is tracked in the [task list](../../todo.md#対応順).

### Phase 0 — Hardware Verification

- Verify Vulkan and DRM Device association.
- Verify required Features and External Memory Capabilities.
- Export the RenderTarget and create a DRM Framebuffer.
- Verify real-device display through Atomic KMS and Double Buffering.
- Verify GPU and KMS Ownership, Layout, and Lifetime.
- Select the sRGB output path.

### Phase 1 — Renderer

- Texture Upload, rectangles, UVs, and Draw Order.
- Linear Premultiplied Alpha Blending.
- Single Submission, Fence, and Resource Lifetime.
- Verify Offscreen Rendering without Wayland.

### Phase 2 — Minimal Compositor

- Smithay, EventLoop, and SHM Surface.
- XDG Shell, Popup, and Subsurface.
- Input, Focus, and Cursor.
- Buffer Release and Frame Callback.
- Physical Output display and finite Resource Limits.

### Phase 3 — Axial WM

- i64 Logical Space and Camera.
- Free Window Placement and Interaction.
- Custom Shader and Animation with a fixed Interface.

### Phase 4 — Desktop / Agent

- Verify the session startup environment and external shell, including panel placement, input, and reserved areas.
- Verify DMA-BUF import, display, and reuse with real EGL / Vulkan clients.
- Verify display and capture of the same screen, and input, images, and disconnection for multiple Seats assigned to the same or different Viewports.

### Phase 5 — Multiple Physical Outputs: Real-Device Verification

- Map each DRM Connector to its Output, Camera, and Seat Input.
- Verify each Output's RenderTarget, Scanout, PageFlip, and Refresh Rate.
- Output hotplug, mode selection at startup and rotation. Changing modes at runtime is unsupported.
- Overlap and independent updates for Outputs displaying the same logical area.

## Acceptance Criteria

Choose [automated checks](guide/testing.md#automated-verification) and [display tests from a TTY](guide/testing.md#display-verification-from-a-tty) based on the change. Items [awaiting hardware verification](../../todo.md#実機確認待ち) must pass on hardware before they meet the criteria below, even if implementation is complete.

### Display and Buffers

- Vulkan-to-Atomic-KMS display works on the target GPU / Output.
- SHM Clients can be displayed, moved, and resized.
- Related synchronized Subsurface state appears atomically, without showing intermediate state.
- Popup, Focus, Grab, Input Region, and Cursor behavior is consistent.
- Reuse of Client Memory after Buffer Release is safe. Also verify reattaching the same Buffer, concurrent use, detach, and destruction.
- Replacing a Texture or destroying a Window while the GPU is running is safe.
- Hidden Surface reappearance and Frame Callback progress work correctly.
- A Frame Callback for a Commit submitted later is not notified early.

### Rendering and Interaction

- Verify distant Camera movement, zoom in and out, and coordinate overflow.
- Alpha 0, translucent compositing, draw order, and sRGB output match reference values.
- Do not continue unnecessary GPU Submissions on a static screen.
- View the same Window from two Viewports: Window movement affects both, while Camera movement affects only its target. Preserve this rule after maximizing or entering fullscreen.
- In the [Swap example](guide/controls.md#swap), swapping right then left restores every Window to its original position. With A overlapping B, moving right places only A beyond D. If a gap between B and D can fit A, it stops there. From the corner in the last diagram, Left moves A above B and Down moves A to the right of B. The Camera stays still whenever A fits inside the current Viewport at normal zoom.
- Continuous operations during interpolation do not cause visual jumps. The final Rect and input hit-testing match with or without animation. The final state is displayed.
- Resource use remains bounded under excessive Client submissions and allocation failures.
- Do not reuse a ScanningOut / Queued Target after a failed KMS Commit.
- No unresolved Vulkan Validation Layer errors remain.
- Custom Shader and Animation can produce Axial-specific visual effects.
- With a top panel, the default launch size matches WMC `resize <target> 50vw 100vh`. Title bar maximization and fullscreen use the same area as WMC `resize <target> full`. Clearing both restores the original rectangle. Check that shell stacking matches click targets.
- Move local, RD, and MCP Viewports apart. Start applications from shortcuts, terminals, and the shell on each Seat. Include a launcher that exits without passing a token. Placement, maximization, and focus follow the launching Seat without moving other cameras or taking their focus.
- Immediately after rendering another Viewport, open dialogs, menus, and submenus from a parent Window. Verify that placement and repositioning use the operating Seat’s Viewport.
- Synchronization and rendering remain correct when reusing DMA-BUFs from EGL / Vulkan clients.

### Multiple Displays and External Connections

- Separate primary-display capture permissions from additional Seat input, and release pressed inputs on disconnect.
- Concurrent requests for multiple Viewports do not mix images or stop physical display progress.
- Multiple physical Outputs operate independently with their own Mode, Refresh Rate, and PageFlip. Overlapping the same logical area does not mix synchronization state.
- Adding, disconnecting, and reconnecting a display preserves other displays and input. Do not reuse buffers from a disconnected display prematurely.
- Swapping the physical displays' top, bottom, left, and right positions does not change Camera positions. Only pointer placement follows the new arrangement.
- While locked, adding an output or terminating the lock client must not resume physical display, input, or streaming. Existing and new connections to independent Viewports can operate Windows in the same World as the Shell, and individually authorized Window streaming continues.
- Verify continuous video and input over a remote connection, and reuse of the spare Seat after disconnection.

Validation Layer success alone does not establish correctness of external synchronization or Protocol behavior. Also test on real hardware and exercise failure paths.
