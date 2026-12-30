# Core and Runtime Responsibilities

[日本語](../../jp/design/README.md) · [Architecture](../architecture.md) · [WM API](../wm.md#wm-and-core-boundary) · [Partial composition](../rendering.md#partial-composition) · [Frame scheduling](../frames.md)

[axial-core](../../../crates/axial-core/src/lib.rs) handles coordinates, input events, draw items, damage and drawing order. Callers supply dimensions, image histories and shader properties. The WM, Wayland adapter and renderer use these types and calculations. [Runtime](../../../src/runtime.rs) connects them. Core damage tests run without Wayland or a GPU.

## From a request to a frame

1. The [Control v1 socket](../../../src/runtime/control/socket.rs) checks line lengths and syntax, then passes typed requests and disconnect events to the event loop. At [execution](../../../src/runtime/control.rs), Runtime checks the Seat, lock state and any target ID and publication generation. A new Viewport with the same name cannot inherit an old request.
2. [Desktop](../../../src/desktop.rs) maps Window IDs to Surfaces. The [WM](../../../crates/axial-wm/src/api.rs) borrows the desktop for each call and updates placement. Runtime applies actions in order and groups redraw reasons by output.
3. [Demand inspection](../../../src/runtime/demand.rs) leaves composition history unchanged. The [output clocks](../../../src/runtime/schedule.rs) reserve time according to priority and target submission times. Only the first selected job needs a current [DrawList](../../../src/draw.rs) for submission. Runtime keeps no queue of old lists.
4. The [renderer](../../../crates/axial-renderer/src/frame.rs) computes changes once for rendering and capture. Runtime records or reuses commands, submits them and handles GPU completion separately from physical presentation.
5. [Frame callbacks](../frames.md#frame-callback) cover eligible requests for submitted or unchanged images. Their timing follows the composition plan and leaves reservations and revisions untouched.

[RD](../remote-desktop.md) and [MCP](../axial-mcp.md) use [axial-desktop](../../../crates/axial-desktop/src/lib.rs) for Viewport capture and Seat input. [axial-rd](../../../crates/axial-rd/src/lib.rs) holds the shared wire format and video processing.

## State across event loop iterations

The [event loop](../../../src/runtime.rs) applies a batch of [Wayland changes](../../../src/runtime/wayland.rs) to Desktop before delivering events to the WM. When input handling needs another Seat, [with_seat](../../../src/input.rs) restores the caller's selection on both success and error. Rendering and capture read the [same pointer state](../../../src/runtime/control/pointers.rs).

| State | Owner and lifetime |
|---|---|
| Layout and DrawList used to inspect demand | [Prepared](../../../src/runtime/demand.rs) keeps them for one dispatch batch. Changes to cursor policy or intervening input can require a new list. |
| Submitted work | `Frames` holds at most one `Submission` from [submission](../../../src/runtime/submit.rs) to GPU completion. Metrics use the dimensions and redraw reasons at submission. |
| Image awaiting presentation | When KMS accepts a commit, the output's `Screen` takes a `Flip`. The [completion handler](../../../src/runtime/presentation.rs) waits for the page flip before allowing reuse. |
| Connector publication | [PhysicalOutput](../../../crates/axial-wl/src/wayland/output.rs) groups placement, the published global and pending feedback for each connector. A lock request for a disconnected `wl_output` cannot claim its replacement. |

When a [disconnect or VT switch](../../../src/runtime/outputs.rs) revokes a presentation, Runtime suppresses successful feedback for the stale image. Each buffer stays alive until its GPU or KMS owner finishes. Restoring the same display mode cannot revive cancelled feedback.

## Settings and external commands

- [Settings](../../../crates/axial-ui/src/pages/live.rs) replaces the draft only after an edit succeeds. A preview has a separate snapshot from the autosaved draft. [Saving](../../../crates/axial-config/src/edit.rs) checks external edits and verifies the resulting configuration. [Runtime](../../../src/runtime/live.rs) keeps the previous schedule for rollback.
- [WMC](../../../crates/axial-management/src/command/mod.rs) uses one command definition for execution and completion. [MCP](../../../crates/axial-mcp/src/actions.rs) validates an input batch before sending it, then updates held keys after each successful action.
- On Linux the [RD codec](../../../crates/axial-rd/src/codec.rs) initializes the GPU for encoding or decoding. The [GPU module](../../../crates/axial-rd/src/gpu.rs) handles image creation and queue ownership transfers.

## Damage baselines

[Composition::update](../../../crates/axial-core/src/damage.rs) borrows images during evaluation. The returned `Changes` borrows the composition and is independent of the image type. Each drawing target and capture session passes its own last applied revision to `changes.damage(previous)`.

| Owner | State | When it advances |
|---|---|---|
| Surface image | Image revision and changed pixel rectangles | When new content is retained |
| Viewport or independent Window capture | Placement and separate content and cursor histories | When the composition is evaluated |
| GPU target | Applied revision and diagnostic marks | When the submission completes |
| Physical output | Displayed image | On the corresponding page flip |
| [Capture session](../../../crates/axial-wl/src/wayland/screencopy.rs) | Last delivered revision | On successful delivery |

Suppose image A is at revision 5, displayed image B is at 6 and a capture target is at 4. At revision 7, A needs changes 6 and 7 while the capture target needs changes 5 through 7. If capture fails after A is updated, the next calculation starts from 7 for A and 4 for capture. A changed source or expired history requires a full update.
