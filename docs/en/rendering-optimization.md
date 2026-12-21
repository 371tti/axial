# Rendering energy use and feature retirement (proposal)

[日本語](../jp/rendering-optimization.md) · [Current partial composition](rendering.md#partial-composition) · [Measurement procedure](guide/testing.md#comparing-performance)

Reduce the energy required to complete the same interaction at the same quality and responsiveness. Textures and composition provisionally use 16 rectangles and 8 generations. There is no additional merge threshold. The [damage optimization measurements](damage-benchmarks.md) separate GPU energy, latency, processing time and work. Whole-system energy measurements are pending.

## Decide what earns its place

| Scope | Reason to keep it | When that reason goes away |
|---|---|---|
| Correctness | Pixel accuracy, synchronization, resource lifetimes, input or access control | Replace it when a simpler design provides the same guarantees |
| User-facing features | A concrete workflow or environment would lose a useful capability | Check who uses it, what alternatives cover and what removal would break. Consolidate duplicate paths and retire features that add no distinct value |
| Performance-only branches, caches and settings | Removing them measurably hurts the same workload by enough to justify the extra state and maintenance | When the difference falls within run-to-run variation, keep the simpler version. Remove experimental switches, obsolete paths and their settings |

Mark unavailable measurements as unverified. Defer new optimizations without evidence. Evaluate existing features against concrete use cases. Avoid permanent experiment flags and usage tracking.

## Where decisions belong

Share the representation of what changed and which generation each consumer has applied. Each operation decides locally when it can skip work.

| Owner | Decision and work saved | Invariant |
|---|---|---|
| [Core demand](../../crates/axial-core/src/runtime/demand.rs) | Distinguish drawing, capture and notification needs per Viewport. Reuse Layout and DrawList within the dispatch batch | Callbacks alone need no GPU work. Keep old bounds, newly exposed content and the final animation state |
| [WL commit](../../crates/axial-wl/src/wayland/surface/damage.rs) | Bound pending requests per coordinate space. Transform and clip to image coordinates using the committed UVs | Cover every change even at capacity. Refresh in full when an intermediate synchronized subsurface attachment was superseded |
| [Texture import](../../crates/axial-renderer/src/lib.rs) | Patch reusable SHM images only. Pack the rectangles into one staging buffer and issue one copy command | Read SHM at commit and upload on first use. Fully initialize new images. Preserve each DMA-BUF commit's lease |
| [Composition history](../../crates/axial-renderer/src/damage.rs) | Project each rectangle for standard draws with unchanged geometry and UVs. Include both positions on moves | Track texture and composition revisions independently, likewise Content and Cursors. Refresh in full when history is insufficient or the source changes |
| [Command recording](../../crates/axial-renderer/src/commands.rs) | Compute damage since the target's revision. Prepare only intersecting draws and sampled images | Blend each pixel once per item. Expand to cover inputs of blurs newly reached by merging. Advance the target revision at GPU completion |
| [Capture](../../crates/axial-wl/src/wayland/screencopy.rs) | Combine source changes since the last successful frame with damage declared for the destination. Measure multi-region copies separately | Distinguish reported source damage from the copy footprint. Advance capture history only on successful `ready`. Preserve required copies and synchronization even with no redraw |

### Smallest useful changes

- Pass a list of half-open rectangles `[left, top, right, bottom]` between WL and Renderer through Core. Distinguish unknown damage on a new attachment, no attachment and no changes since the same revision.
- Combine the existing `Area` and `include` in a Renderer-local `Region`. Store the common single rectangle inline. Resolve overlaps and merge at no extra area. At capacity, combine the incoming rectangle with the one adding the least area. This depends on input order. Avoid exhaustive search.
- Textures and composition layers use the same `History`. Project individual rectangles in generation order. Keep images and client references out of history.
- Keep extra work introduced by an upload or draw local to that operation. Never write those enlarged bounds back into shared history. Visible changes to blur output do belong in history.

## Upload and composition results

The renderer at `555ca9e` and the 16-region version used the same [SHM client](../../crates/axial-wl/examples/wayland_check/damage.rs) on an RTX 4070 SUPER in a release build, headless at 1280×720 and 60 Hz, for 120 iterations each. A separate pixel comparison checks correctness against full composition.

| Workload | Upload B/frame | Redraw px/frame | Mean CPU recording µs | GPU p95 µs |
|---|---:|---:|---:|---:|
| `damage-single` | 99,840 → 99,840 | 27,500 → 27,500 | 29.8 → 29.5 | 12.74 → 12.58 |
| `damage-rows` | 3,095,040 → 199,680 | 777,500 → 55,000 | 32.0 → 33.9 | 135.52 → 17.25 |
| `damage-square` | 2,219,904 → 36,864 | 558,076 → 10,920 | 30.9 → 43.1 | 101.50 → 11.90 |
| `damage-sparse` | 3,065,952 → 451,584 | 770,144 → 123,937 | 31.0 → 43.6 | 136.80 → 31.68 |

For `damage-dense`, both versions redrew 43,264 px. GPU p95 changed from 15.46 to 15.74 µs, with no demonstrated speedup. Scattered updates reduced transfers but raised draw calls from 2 to 16 for both `damage-square` and `damage-sparse`. CPU recording excludes SHM copies at commit. These short runs do not measure energy.

## Comparing limits

Short release runs on an RTX 4070 SUPER, headless at 1280×720 and 60 Hz, with 120 iterations per case. Each row shows per-frame results for 64 row-major updates in `damage-sparse`. Uploads count staging-to-image transfers. CPU time covers command recording.

| Limit | Upload (B) | Redraw (px) | Draw calls | Mean CPU (µs) | GPU p95 (µs) |
|---:|---:|---:|---:|---:|---:|
| 8 | 502,272 | 137,104 | 8 | 37.7 | 33.2 |
| 16 | 451,584 | 123,937 | 16 | 44.6 | 31.7 |
| 32 | 350,208 | 97,185 | 32 | 55.8 | 29.0 |
| 64 | 147,456 | 43,681 | 64 | 85.0 | 21.9 |

For `damage-square`, a limit of 8 uploaded 156,672 B (264,192 B in column order). At 16 or more, both orders uploaded 36,864 B. The smallest candidate that avoids excess transfers here is 16. A limit of 64 saves more bandwidth on scattered updates but adds draw calls and CPU work. Decide on a final limit using measured energy and responsiveness.

One full eight-generation history occupied 1,384, 2,408, 4,456 and 8,552 B at limits of 8, 16, 32 and 64 respectively. These figures count the types and reserved elements in this build, excluding allocator metadata. Reserve the smaller of the texture damage count and the limit up front. One rectangle stays inline. Building a region from 16 separated rectangles now takes one allocation instead of four allocation or growth steps.

## Estimating merge cost

The limit bounds worst-case work. Compare **8, 16, 32 and 64 rectangles** with history fixed at 8 generations. Each bit in the draw mask identifies one area, so exercise the highest bit and overflow at each limit. Evaluate voluntary merges below the limit separately.

The table gives areas produced by `include` at `091a69c` with only the limit changed. Place 24 × 24 px rectangles in 4 columns and 4 rows, starting at the top left in row-major or column-major order. The calculation excludes filtering, blur, rendering time and power consumption.

| Horizontal × vertical spacing between origins and insertion order | Limit 1 | Limit 8 | Limit 16 |
|---|---:|---:|---:|
| 26 × 26 px, row-major | 10,404 | 9,600 | 9,216 |
| 960 × 540 px, row-major | 4,774,176 | 108,288 | 9,216 |
| 960 × 540 px, column-major | 4,774,176 | 188,928 | 9,216 |

Divide the extra pixels by the number of rectangles eliminated. Going from 16 to 8 costs 48 px per rectangle in the dense case and 12,384 px in the sparse row-major case. **This measures the cost of merging.** The acceptable cost requires measurement.

1. For the same operation and pixel format, compare two separate rectangles with their bounding box. Hold the original area constant and vary only the gap to locate the crossover. Vary uploads and composition independently.
2. Choose a conservative threshold `T` in pixels per rectangle at the upper end of the range where merging consistently helps. Let ΔA be the extra area and ΔN the number of rectangles eliminated. Allow voluntary merges only when `ΔA ≤ T × ΔN`. Reuse the existing extra-area calculation without adding an exhaustive search.
3. This approximation assumes comparable work per pixel. If merging samples another texture or introduces a blur, area alone is inconclusive. Initially skip voluntary merges in those cases. Remove the rule if a threshold fails to help consistently across representative workloads. Retain merges required for capacity and correctness.

**Decision** — Two 128×20 px rectangles were separated vertically by 4, 16, 64 and 512 px. Merge either uploads or composition alone, measure 120 iterations and repeat in reverse order. Merging uploads showed no consistent gain and increased traffic from 20,480 B to 282,624 B at 512 px. Merging composition alone saved about 0.26 µs of p95 GPU time at 4 px and added about 0.8 µs at 512 px. These small gains do not justify extra checks for newly intersected content. Merge only on overlap, zero added area or capacity pressure.

## Comparison order and stopping conditions

1. **Measure the full interval.** Extend [existing aggregation](../../tests/benchmark.py) with totals. Track submissions, presentations, CPU stages, GPU time, composited pixels, uploads and copies per output. `wake` counts dispatches. Count CPU-side SHM copies at commit separately because `upload_bytes` misses those replaced before submission. Count shared work once.
2. **Change one variable at a time.** Compare the original 1 rectangle per Surface and 8 for composition with 8 throughout, then vary only the limit. Replay identical inputs for all candidates. Include typical updates of 1–2 rectangles, two distant rows in one commit, counts just below, at and above each limit, dense and sparse updates, different insertion orders and accumulated generations. Check pixel equality against full draws, reuse and release first with alternating targets, different scales, transparency and blur. Account for command counts and history memory use. Prefer the smaller limit when results are equivalent. Test the threshold separately at the chosen limit.
3. **Follow the remaining cost.** For idle and single-output changes, check unnecessary wakes, layout builds and submissions. During streaming, isolate composition, copying and encoding. Skip subdivision when panning or zooming already requires a full redraw. Defer persistent caches, occlusion tests and RD-specific paths.
4. **Make the decision.** Repeat the same input sequence and idle period in Release with the same GPU, outputs, brightness and power settings. Alternate comparison order. Measure joules from the change in an energy counter or the integral of power over time. Check average watts at idle, input-to-presentation p95 and deadline miss rate during interaction. Distinguish whole-device readings from GPU readings. Report unavailable metrics as N/A. Work counts alone cannot establish energy savings.

Avoid periodic wakeups for measurement. Preserve image quality, resolution, input responsiveness, output cadence and [synchronization and lifetimes](buffers.md). Keep the smallest change with a demonstrated benefit.

## Repeated work before drawing a Viewport (#92)

On `opt/viewport-demand`, each output retains only the reasons for cursor and WM changes while the GPU is busy, a page flip is pending or the next headless frame is not due. Once drawing is possible, Axial compares the latest state with the last composition. Input handling, Surface updates and checks on captured Viewports proceed immediately. Layouts and draw lists never persist across dispatches.

We compared the trial with its branch point `d31aed8` in Release, headless at 1280×720 and 60 Hz on an RTX 4070 SUPER. We reversed build and workload order on the second pass. Each workload ran for three seconds per pass. The 240 Hz variant used the same coordinate sequence as `pointer`, sending 240 commands per second for one second of warm-up and three seconds of measurement. The table sums both passes. Preparation time includes Layout and DrawList construction for submitted frames and unused inspections (`inspect`).

| Workload | Unused pairs built | Preparation ms | Submissions |
|---|---:|---:|---:|
| Pointer | 354 → 0 | 1.039 → 0.644 | 360 → 360 |
| Zoom | 346 → 0 | 2.547 → 2.344 | 360 → 359 |
| Pointer (240 Hz input) | 362 → 0 | 0.827 → 0.541 | 360 → 360 |

Idle and callback-only runs had zero submissions on either build. In a separate 10 Hz test, two moves 25 ms apart followed by silence produced a second submission about 100 ms after the first on both builds. Eliminating unused work saved less than 0.4 ms of preparation per six-second workload. Zoom differed by one submission within the measurement interval. Effects on process time and energy remain inconclusive. Keep the trial separate pending multi-display measurements.

### Idle inhibition checks

In the same environment we attached a `zwp_idle_inhibitor_v1` to the frontmost SHM window and requested regular idle notifications with a 10 s timeout through `ext_idle_notifier_v1`. We compared one and 16 windows, waiting for 180 frame callbacks or sending 180 pointer moves at 60 Hz. The table gives totals for two runs. Temporary instrumentation timed dedicated layout builds and occlusion checks separately.

| Workload | Windows | Checks | Dedicated layouts | Layout time ms | Occlusion time ms |
|---|---:|---:|---:|---:|---:|
| Idle | 1 | 0 | 0 | 0 | 0 |
| Callbacks only | 1 | 718 | 718 | 1.82 | 1.41 |
| Pointer | 1 | 1,079 | 719 | 1.09 | 1.72 |
| Callbacks only | 16 | 1,078 | 1,078 | 7.21 | 1.66 |
| Pointer | 16 | 1,075 | 716 | 4.27 | 1.83 |

Dedicated layouts were missing from the trace. They now count under `inspect`, while layouts shared with rendering count only once. The separate occlusion timer was removed after the trial. Idle produced no periodic wakes. Even with 16 windows, dedicated layout work took at most about 7 ms over roughly 6 s. We deferred caching visibility across occlusion, animation and capture changes. Physical multi-output operation and display blanking remain unverified.
