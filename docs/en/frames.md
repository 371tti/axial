# Rendering Schedule and Presentation Timing

[日本語](../jp/frames.md)

[Architecture](architecture.md) · [GPU Synchronization](buffers.md) · [Outputs and Capture](outputs.md) · [Wayland](wayland.md)

## Rendering Demand and Event Loop

For each physical output, rendering demand is determined by Surface, WM, and Cursor changes, ongoing visible animations, and capture requests. Render to an external buffer only when a capture is requested. When both kinds of demand exist, serve them alternately. Process external capture requests in arrival order. Allow at most one GPU submission across the compositor at a time. Wait for PageFlip completion only on the physical output concerned.

Only redraw Viewports affected by a change. Once rendering is possible, build Layout and DrawList from the latest state. Checking demand leaves history intact. Alternating targets share the source’s [partial composition](rendering.md#partial-composition) history. Each target records its own generations on GPU completion and accumulates changes since those generations on its next use.

The WM combines changes to placement and stacking order into one redraw request per operation. Wayland tracks the normal and thumbnail surfaces in the last frame submitted for each output. Damage checks, frame callback scheduling and output membership notifications share this record. Capturing an individual window leaves output membership unchanged.

Wayland applies synchronized child changes with the parent and distinguishes pixel, appearance, geometry and input region changes. A callback-only commit still validates the role and skips draw data construction. Input and drawing share the window bounds resolved for each layout. When only pixels change and both the layout and pointer are stationary, keep the existing input target.

To draw another Viewport’s outline and name while Mod is held, sample both cameras at the same frame timestamp. Use those same projections for the other Viewport’s Seat cursors and name tags. Use an 80 ms cubic ease-out in the source Viewport’s screen coordinates before projection. The cursor responds immediately and slows near the target. A new update starts from the current interpolated position. Cursors in the same Viewport and input hit testing use actual coordinates. Interpolation generates no input events.

- A successful Submit consumes the current demand. Preserve demand for another frame when `layout.next_frame` is true or while another Viewport’s moving outline or cursor can affect the display.
- State changes after Submit set Dirty again.
- A failed Submit or KMS Commit must not lose redraw demand. Bound retry intervals and attempts.
- For surface-only updates with unchanged normal and thumbnail membership, compare the composition revision after occlusion culling with the image currently on display. If they match, skip GPU submission and PageFlip and pace Frame Callbacks using the idle rules. Check the active scanout buffer on physical outputs and the output’s render target in headless mode.
- Keep the regular submission path for capture, pending Presentation Feedback, lock screens, animations, and drawing or clearing `debug damage` marks.
- When only Frame Callbacks remain on unchanged content, use the output refresh interval since the last notification, subject to thumbnail throttling. Use the shortest interval across physical outputs displaying the Surface. Skip GPU submission and PageFlip. Pending redraw or presentation takes precedence. An idle callback never signals successful Presentation Feedback or Buffer Release.
- Do not keep rendering for callbacks belonging only to hidden Surfaces.

```text
EventLoop
    → Dispatch Wayland / Input / DRM / Timer
    → Reflect Committed State
    → Update WM / Apply Actions
    → Process GPU Completion / Presentation
    → Render If Possible
    → Wait For Events
```

GPU Completion and PageFlip are separate events. For physical outputs, PageFlip advances continuous rendering. Do not introduce an independent FrameClock, Deadline Prediction, or Slack Scheduling.

Separate state-change processing from the interval in which rendering starts. Bound the amount of Dispatch work so a continuous event stream cannot postpone rendering forever.

When there is neither rendering demand nor unfinished work, let the EventLoop sleep and do not run the GPU.

## Frame Callback

A Frame Callback prompts the client to supply the next frame. It is distinct from Buffer Release and Presentation Feedback.

A Window visible only outside the 1:1 frame (`Viewport.rect`) while zoomed out is a **thumbnail**. Apply this table in order across physical outputs and virtual outputs currently being captured. Do not include virtual outputs without an active capture request.

Between captures, pointer motion on a virtual output allows one pending Frame Callback on the target Surface. Coalesce motion on the same Seat to its latest target. Respect the refresh interval and thumbnail limit, and give existing display or capture callbacks priority. Motion alone does not start a capture or a continuous render loop.

| Window visibility | Notification frequency |
|---|---|
| Visible at least partially in any 1:1 frame | Normal |
| Visible only as a thumbnail | Limited by `thumbnail_fps` |
| Not visible anywhere | Defer notification |

If `thumbnail_fps` is positive, limit notifications to each Surface to that many per second. If it is `0`, defer them. If it is `null`, send notifications at the normal rate for thumbnails as well.

Panning also moves the 1:1 frame. A Window entering the frame immediately returns to normal notification frequency. Throttle completion notifications (`wl_callback.done`) for visible Surfaces' `wl_surface.frame`. Keep pending requests until they can be notified. Do not wake periodically when there are no requests.

Do not cap the Viewport's compositing FPS based on zoom. Continue to update camera operations and the cursor normally, and composite content committed independently by clients normally.

### Selecting the Frame to Notify

After determining the notification frequency, choose one source so the same Callback is not sent more than once. When rendering, use successful PageFlip as the notification point for physical outputs, and render completion for headless and virtual Viewports.

- If the same Surface overlaps a physical and virtual output, prefer the physical output displaying that update. A virtual capture alone must not consume a callback intended for a physical output.
- If physical outputs overlap, the first Submission that draws the target Commit takes the Callback. Other outputs must not resend it, but retain their own GPU-use references.
- Keep GPU-completion and PageFlip waits and callbacks separate. While physical-output readback awaits presentation, defer virtual captures that use the same capture-request management resource.
- WL collects committed, notifiable callbacks from visible Surfaces targeted by a Submission and holds them until the corresponding presentation result.
- On successful presentation, notify each relevant Callback once. Process callbacks committed after submission on a later frame.
- On presentation failure, return unnotified callbacks to the next processing attempt. Handle callbacks for destroyed Surfaces and similar cases according to the Protocol.
- Suppress callbacks for hidden Surfaces and resume processing when they become visible again.
- Determine Frame Callback eligibility by intersection with the displayed region. Do not account for complete occlusion by another Window.

Handle Buffer Release independently according to when client memory is no longer in use.

## Presentation Feedback

Associate each [presentation-time](https://wayland.app/protocols/presentation-time) Feedback request with the next Commit of its target Surface. Complete it exactly once with `presented` when that update is confirmed displayed, or `discarded` if it is replaced without display or the Surface is destroyed before display.

For physical outputs, retain the PageFlip time for the update at precision consistent with `clock_id`. Even when the same update appears on multiple outputs, use a single output as the notification reference. Do not report GPU completion or completion of capture readback as physical presentation. Continue delivering feedback when statistics are disabled.

For updates presented only to a headless or virtual output, use the time the composited frame is handed to that output's consumer. Distinguish this from physical presentation and display time on an RD client. Do not set hardware-derived flags that cannot be obtained. A readback alone must not generate another notification for the same update.

## Per-Viewport Rendering Metrics

Correlate rendering demand, GPU submission, completion, and presentation by Viewport ID and Frame ID. Do not mix results from different outputs. Report unavailable values as `N/A`.

| Metric | Measurement |
|---|---|
| Rendering FPS and count | Composited frames completed per unit time. Separate submissions, GPU completions, presentations, and discarded frames |
| CPU | Time spent building Layout and DrawList and recording draw commands |
| GPU | Compositing time measured with Vulkan Timestamp Query. Collect after GPU completion without waiting for measurement |
| Presentation | Difference between PageFlip times on the same output, and time from GPU submission to PageFlip measured on the same clock |
| Redraw reason | Surface update, WM operation, cursor, animation, Frame Callback, capture, etc.. Retain reasons for merged demand |

Use the same PageFlip event as [Presentation Feedback](#presentation-feedback) for physical presentation time. Exclude capture-only frames from physical presentation totals. Measure virtual-output compositing completion separately from presentation on the remote client.

The on-screen display includes the target Viewport's resolution, refresh rate, and these statistics. Show the latest confirmed values during normal rendering. Updating numbers alone must not request a redraw or timer wakeup. While idle, the last values remain visible, so compare submission counts to verify that no rendering is occurring.

### Live statistics in WMC

The [panel](wmc.md) returns Viewport totals immediately on `info stats`. Subsequent samples show the measured interval and completion count about once a second. FPS divides completed compositions, including captures, by the actual interval in seconds. An idle sample shows 0 FPS. Unavailable values appear as a dash.

- **Host time per frame** shows mean elapsed time for layout, draw list construction, recording and `vkQueueSubmit2`. This includes time the thread spent waiting. GPU mean and p95 include only frames with available timestamps.
- **Redrawn** averages each frame’s redrawn fraction of its submitted area. Draw calls are averaged per frame. Command reuse, upload bytes and copy bytes are totals for the interval. Copies include transfers into scanout images. The footer combines redraw reasons across the sample.
- **Viewport totals** count submissions, GPU completions, physical presentations and discards since Viewport creation. Cancelling a presentation after GPU completion counts both a completion and a discard. Physical displays also show the last flip interval and submission-to-flip latency.

The default path keeps counters. Detailed timing runs only while subscribed or when `--stats` or `--stats-csv` is active. Query usage changes between submissions. After fence notification the event loop reads timestamps without waiting and hands each interval to the existing reply thread. That thread computes means and p95 and writes the report to the panel. If the queue is full, the compositor skips that automatic update.
