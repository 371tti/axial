# Frame scheduling and client notifications

[Contents](../index.md)

One commit has three distinct milestones. The client may prepare another frame, reuse the backing memory or learn that the frame was presented. For example, SHM memory can be released once copied. If another update replaces it before submission, the presentation result is `discarded`.

## Rendering priorities and start times

[Demand](../../../src/runtime/demand.rs) belongs to an output. The compositor allows one outstanding GPU submission globally and one pending flip per output. B can render while A awaits a flip. Bounded event dispatch leaves room to render under continuous input. The loop sleeps when no work is due or outstanding.

1. [Output clocks](../../../src/runtime/schedule.rs) use physical flips or the first headless GPU completion. On a 10 ms display, round a 15 ms cadence’s targets of 15, 30 and 45 ms up to 20, 30 and 50 ms. Advancing from rounded times would drift to a 20 ms cadence.
2. Work backward from presentation by subtracting post-submit time and CPU preparation. For each estimate, adopt longer samples immediately, shrink by 1/64 of the difference for shorter ones and add `frame_margin_us`. A single fast sample cannot erase the allowance for a spike.
3. Reserve higher `sync_priority` first. Within a rank, pack backward from later deadlines. Fit captures in gaps and give them a turn after one period even if the estimate exceeds the gap. Alternate window and viewport capture and rotate among viewports.
4. Record and submit just the first runnable job using the latest images. Success consumes current demand. Ongoing animation and later changes remain pending. Retryable submission and KMS failures allow three attempts total, 16 ms apart.

## Frame Callback

The [callback dispatcher](../../../src/runtime/callbacks.rs) combines output visibility, capture requests and pointer movement across seats for each surface. It passes output indices and timing data to the [scheduler](../../../src/runtime/schedule.rs). Keeping both current opportunities and previous ticks in output registration order lets the scheduler match them in a single pass even when the set of outputs changes.

Complete `wl_surface.frame` requests once in commit order through the submitted image or an [image matching the display](rendering.md). A late flip on another output cannot consume newer requests. Notification alone requires no GPU submission. [Buffer release](buffers.md) proceeds independently.

- Across physical and actively captured outputs, intersection with any unzoomed viewport rectangle gives normal cadence. Windows visible only beyond those bounds when zoomed out use `thumbnail_fps` per surface. Zero holds callbacks and null removes the cap. Hold offscreen requests. Other windows’ occlusion does not affect this test.
- Shared surfaces follow the highest-priority synchronized output, breaking ties by shortest period. Coalesce opportunities within half a period. Without fixed cadence, updates, captures and virtual pointer motion create opportunities. Motion alone can advance the last destination per seat once without triggering capture.
- Default `immediate` and experimental Spread, Batch and Hybrid adjust notification timing. Client execution order is unspecified. For response estimates, associate the preceding callback when the commit arrives. Waiting until acquire completes can pick up a different callback.

## Presentation Feedback

[Presentation feedback](../../../src/runtime/presentation.rs) follows the next commit and uses one reference output even when several show it. Replacement or destruction before display yields `discarded`. The following clocks govern `presented` even with [statistics](performance.md) disabled.

| Output | Timestamp and interval |
|---|---|
| KMS | The flip containing this update. Capture completion cannot advance it. |
| Headless | GPU completion handling time. Mode period as minimum interval in v2, zero in v1. |
| Virtual viewport capture | Zero in both versions because there is no fixed cadence. Readback alone cannot repeat feedback. |
