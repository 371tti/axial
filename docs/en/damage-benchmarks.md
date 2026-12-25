# Damage optimization measurements

[日本語](../jp/damage-benchmarks.md) · [Design and acceptance criteria](rendering-optimization.md) · [Benchmark procedure](guide/testing.md#comparing-performance) · [Paint order prototype](#draw-order) · [Renderer comparison](#draw-order-gpu) · [Occlusion culling](#occlusion-wm)

## Changes in v0.2.1

Each row compares one change under its own workload in a Release build at 1280×720 on an RTX 4070 SUPER. The results cannot be combined into a single speedup for the release.

| Change | Workload | Result |
|---|---|---|
| [Keep up to 16 separate damage rectangles](#workloads) | Nine workloads in total, including idle, sparse updates and zoom | Uploads fell from 6.23 to 0.68 GB and Axial CPU time fell by 37.7% |
| [Reuse a staging buffer after GPU completion](#staging) | 2,400 updates across five workloads | Axial CPU time fell from 1,687 to 575 ms |
| [Limit backdrop blur updates](rendering-optimization.md#disjoint-backdrop-blur-fragments-93) | Move a 16×16 px rectangle in a gap between 16 blur fragments | Pixels redrawn per frame fell from 424,620 to 272 |
| [Copy separate capture regions in one command](#capture) | Update two distant rows | Bytes copied per capture fell from 3,110,000 to 220,000 |

Across the nine workloads, both builds averaged **37.94 W** on the GPU. This comparison showed no measurable energy savings. We left out early merging of nearby rectangles because its benefit reversed under some workloads.

## Separate the outcomes

| Goal | Compare | Scope here |
|---|---|---|
| Energy | J for equal work, mean W at idle | Whole GPU through NVML. CPU and system energy unmeasured |
| Latency | p95 from submission to completion notification | Includes waiting and delivery until the CPU observes GPU completion. Input to physical display unmeasured |
| Processing time | CPU recording time, GPU execution time | CPU recording excludes SHM copies and rectangle handling at commit |
| Work | Bytes uploaded, pixels redrawn, draw calls | Explains which operations changed |

For each change record the workload, baseline, conditions, differences and variability by metric, and the decision. Leave missing or inconsistent effects unconfirmed.

## 1. Where changes are retained and how many to keep

1. `3d16a12` through `555ca9e` counted copies and scene preparation even when they did not lead to a submission.
2. `bec2dd0` and `09f94bc` preserved separate changes in texture and composition history and uploaded them to reusable SHM textures with one command.
3. `75c3f50` compared limits of 8, 16, 32 and 64. The smallest candidate avoiding extra uploads on a sparse 4×4 pattern was 16. A limit of 64 reduced sparse uploads further but raised recording time. See [the limit comparison](rendering-optimization.md#comparing-limits).
4. `429178b` recorded trials combining two already processed rectangles at upload or composition. Combining uploads unconditionally showed little benefit. The next question was whether the initial intersection tests could be avoided.

## 2. Merging before intersection tests

In [Region::new](../../crates/axial-renderer/src/damage.rs) at `2854a9b`, grow a single bounding box in input order. Pass it to the existing `include` when a merge fails and flush the last box at the end. No sorting or all-pairs search. Both SHM copies and texture history change.

For 8 rows of 8 rectangles of 24×24 px with 4 px gaps on both axes, the first trial merged aligned rows or columns across gaps of at most 4 px. The 63 neighbor checks reduced existing intersection tests from 1,608 to 28. Permuting the input as `(13 × i) mod 64` gave 1,493 tests in both versions.

### Estimating extra pixels

Let A be the current box, B the next rectangle and C their bounding box. Vertical bars denote pixel counts.

```text
Exact      D = |C| − |A| − |B| + |A ∩ B|
Estimate   d = max(0, |C| − |A| − |B|)
Candidate  d ≤ min(T, floor(min(|A|, |B|) / k))
```

For disjoint rectangles the estimate is exact. It undercounts overlap costs. For two 10×10 squares offset by 5 px along both axes, D is 50 and d is 25. Both variants always emit C on a merge and leave final overlap resolution to the existing code. T limits the estimated cost per merge and k protects small updates. Neither bounds the final area after forced merges, scaling or blur.

For the 8×8 pattern above, the median of 9 batches of 10,000 optimized rectangle builds was 2,193 ns per build for the existing code, 110 ns for alignment and gap only, 151 ns for exact cost with T=512 and k=4 and 137 ns for the estimate. On permuted inputs the existing code took 2,126 ns and the estimate 2,157 ns. Avoiding calls to the existing loop mattered more than avoiding the overlap area calculation.

### Sweeping the constants

Each row contained 16 equal rectangles. Widths were 1, 4, 8, 16, 24, 32, 64 and 128. Heights were 1, 8, 16, 24, 32, 64, 128, 256, 512 and 1024. Gaps were 1, 2, 3, 4, 6, 8, 16, 32 and 64 px. Rows were aligned or staggered vertically by 1 px on alternating rectangles. Each of the 1,440 layouts ran with 63 combinations of T (powers of two from 32 through 4,096 or unlimited) and k (1, 2, 4, 8, 16, 32 or no ratio limit). Selected results show the reduction across 23,040 input rectangles and the worst texture area growth for one layout.

| T (px) | k | Rectangle reduction | Max area growth | Max additional px per layout |
|---:|---:|---:|---:|---:|
| 128 | 8 | 8.2% | 11.7% | 1,920 |
| 512 | 8 | 13.9% | 11.7% | 7,680 |
| 512 | 4 | 21.8% | 23.4% | 7,680 |
| 1,024 | 4 | 26.2% | 23.4% | 15,360 |
| 512 | none | 50.8% | 12,100% | 7,680 |
| none | 4 | 34.1% | 23.4% | 491,520 |

An absolute limit alone can inflate tiny transfers. A ratio alone permits large absolute costs on large updates. These synthetic layouts have equal weight regardless of how often applications generate them.

### Where the GPU result changes direction

The [SHM client](../../crates/axial-wl/examples/wayland_check/damage.rs) ran at 1280×720, 60 Hz, Release, headless on an RTX 4070 SUPER (620.85.02). Place 16 equal rectangles in one row starting at (32, 32). Compare the current code to a forced single row twice in reverse order, 120 frames each. The table averages the two GPU p95 values.

| Width×height and gap (px) | Additional px per merge | GPU p95 (µs) |
|---|---:|---:|
| 24×24, 4 | 96 | 12.70 → 10.29 |
| 24×24, 16 | 384 | 11.98 → 10.96 |
| 24×24, 48 | 1,152 | 11.76 → 12.86 |
| 24×128, 4 | 512 | 20.69 → 17.98 |
| 24×128, 8 | 1,024 | 20.78 → 19.20 |
| 24×128, 16 | 2,048 | 20.00 → 21.52 |
| 24×512, 4 | 2,048 | 48.03 → 46.26 |
| 24×512, 16 | 8,192 | 48.27 → 61.26 |

Even a cost of 2,048 px produces opposite outcomes on two shapes. T=512 and k=4 allowed a 4 px gap on both 24×24 and 24×128 rectangles, which made this combination a candidate for further measurement. A general optimum remains unknown.

## 3. Remeasuring energy and latency

On the same GPU and resolution, warm up for 12 updates and measure 3 loops of 120 updates in one interval. Alternate execution order over 4 pairs. Each difference below is the median of the 4 paired differences (new minus old), with the minimum and maximum in parentheses. Negative means a reduction. NVML includes other applications on this GPU. Each interval lasted about 6 seconds. Compare within each experiment only.

As a check on variability, two consecutive 240-frame runs of `damage-dense` on the same current binary consumed 160.865 J and 157.278 J. This single pair does not establish an error bound. Small differences alone cannot establish energy savings.

### Early merging (current → T=512 and k=4)

Row-major order, start at (32, 32), gaps of 4 px. Times in µs, energy in J.

| Rectangle and grid | Upload B/frame | Δ mean CPU recording | Δ GPU p95 | Δ completion p95 | Δ GPU energy |
|---|---:|---:|---:|---:|---:|
| 24×24, 16×1 | 36,864 → 42,624 | -15.85 | -7.07 | +58 (-173…+240) | -0.84 (-3.22…+1.12) |
| 24×24, 8×8 | 165,888 → 168,960 | -8.71 | -6.11 | -81 (-173…-52) | +3.31 (+2.08…+6.87) |
| 24×128, 16×1 | 196,608 → 227,328 | -14.86 | -16.13 | -98 (-148…+16) | +2.22 (-1.17…+4.13) |

**Decision** — Processing time improved. Completion notifications arrived earlier on the 8×8 grid in every pair and energy use rose in every pair. Single-row latency and energy varied in direction. Given these results and the input order dependency, leave early merging out of the default renderer.

### Preserving multiple rectangles (`555ca9e` → `2854a9b`)

Both versions ran the same benchmark client. Times in µs, energy in J.

| Existing benchmark | Upload B/frame | Δ mean CPU recording | Δ GPU p95 | Δ completion p95 | Δ GPU energy |
|---|---:|---:|---:|---:|---:|
| damage-rows | 3,095,040 → 199,680 | -0.76 | -156.38 | -387 (-445…-149) | +0.26 (-1.15…+2.59) |
| damage-sparse | 3,065,952 → 451,584 | +13.86 | -117.82 | -145 (-313…-56) | -2.74 (-7.20…-0.51) |
| damage-dense | 169,744 → 156,672 | +2.80 | +3.34 | +48 (-147…+124) | -0.90 (-5.28…+1.43) |

**Decision** — With 64 sparse updates, GPU energy and completion latency fell in all pairs while CPU recording time rose. Two distant rows completed earlier in all pairs. Energy and latency results for dense updates remain inconclusive. Keep multiple rectangles and use system energy and physical presentation measurements to finalize the limit.

## 4. Check whole-process CPU time separately

[Process CPU time](guide/testing.md#measuring-power-and-latency-separately) includes SHM copies and rectangle processing before command recording. The CPU and GPU were measured together on a Core Ultra 9 285K and RTX 4070 SUPER using the same 360 frames and four pairs as above. CPU package energy was unavailable due to counter permissions.

`damage-rows` and `damage-sparse` compare before and after preserving multiple rectangles. `gap4` compares the existing code with early merging on the 8×8 grid of 24×24 px updates. Arrows show medians per version. CPU time changes and GPU energy differences are paired medians (minimum to maximum). CPU utilization is relative to one logical CPU.

| Workload | Axial CPU ms total | CPU time change | CPU utilization | Recording µs/frame | Δ GPU energy J |
|---|---:|---:|---:|---:|---:|
| `damage-rows` | 430.2 → 188.8 | -56.2% (-57.3…-55.8%) | 7.13% → 3.13% | 37.5 → 38.2 | -0.81 (-3.69…+5.32) |
| `damage-sparse` | 440.2 → 226.7 | -48.3% (-50.6…-41.1%) | 7.30% → 3.76% | 37.0 → 51.1 | -0.26 (-1.96…+1.09) |
| `gap4` | 198.3 → 194.3 | -2.3% (-5.0…+1.4%) | 3.28% → 3.22% | 49.8 → 43.3 | +3.21 (+0.13…+3.94) |

**Decision** — Preserving multiple rectangles reduced Axial CPU time in every pair on both workloads. Recording alone increased for sparse updates, reversing the conclusion if taken in isolation. The GPU energy reduction observed above was inconsistent on retest. Early merging shortened recording time, but total CPU time varied in direction and GPU energy rose in every pair. Keep the current renderer. CPU time alone cannot establish CPU package or system energy savings.

<a id="staging"></a>
### Staging buffer reuse (`opt/staging-reuse`)

Compared `d31aed8` with `0e660a1`. Even a partial image update used to allocate a Vulkan buffer and its memory for every upload. After GPU completion [the renderer keeps one buffer](buffers.md) of up to 4 MiB and reuses it if the next transfer fits. Pending and in-flight textures retain exclusive ownership of their buffers.

RTX 4070 SUPER, Release, headless 1280×720 at 60 Hz. After warm-up each workload ran for 240 updates per interval, first before → after, then after → before with the workload order reversed. CPU time and NVML GPU energy sum both intervals per build. Each p95 measures a single interval from submission to GPU completion notification. Physical presentation is outside the interval.

| Update | Total Axial CPU ms (before → after) | Notification p95 µs (before → after) | Whole GPU J (before → after) |
|---|---:|---:|---:|
| One row | 229.8 → 72.6 | 791 / 811 → 500 / 524 | 324.74 → 324.48 |
| Two distant rows | 246.1 → 76.9 | 924 / 745 → 458 / 495 | 323.77 → 329.53 |
| Variable row width | 224.1 → 70.5 | 734 / 805 → 496 / 553 | 330.66 → 328.29 |
| Full frame | 675.5 → 243.2 | 1,171 / 1,137 → 579 / 663 | 340.93 → 331.12 |
| 64 scattered patches | 311.4 → 112.0 | 913 / 933 → 537 / 465 | 334.64 → 330.29 |

Run the fixed cases with `./test.sh bench damage-single damage-rows damage-sparse --loops 2 --energy nvidia:0`. Two temporary variants used the same client. The variable case changed 64×20 px at (16, 48) and cycled the declared width from 64 to 1,024 px in steps of 64. Full frames changed 1280×720 px.

- **CPU and notification latency**　Across 2,400 updates, CPU time fell from 1,687.0 to 575.0 ms (−65.9%). Notification p95 fell in every pair. Upload bytes, pixels redrawn and draw counts matched.
- **GPU and energy**　Full-frame GPU execution p95 rose from 176–177 to 183–185 µs. Total GPU energy went from 1,654.740 to 1,643.705 J (−0.7%) and rose for two rows. CPU package and system energy remain unmeasured. CPU time and notification latency are the reasons to consider this change.
- **Alternatives**　In a separate variable-width trial of two runs of 120 updates, exact-size reuse took CPU time from 111.4 to 105.4 ms. Reuse by capacity took 33.5 ms and adding persistent mapping took 34.3 ms. Persistent mapping showed no consistent advantage, so each write still maps and unmaps the buffer.

<a id="workloads"></a>
## 5. Energy across nine workloads

We compared `555ca9e` (before preserving multiple rectangles) with `8dd35ad` using the same test clients. Both used Release builds, headless 1280×720 at 60 Hz, a Core Ultra 9 285K and an RTX 4070 SUPER (620.85.02). We ran the builds back to back for each workload, reversing both workload and build order on the second pass. Each interval lasted about six seconds, with three loops for idle and damage and two for pointer and zoom. Startup and warm-up were excluded.

Each row sums both passes. NVML measures the entire GPU board, including other processes. Mean power divides total joules by total seconds measured by the meter. CPU time covers all Axial threads. CPU package energy was inaccessible due to permissions. Whole-system energy was also unavailable.

| Workload | Before GPU J | Current GPU J | Change J | Current mean W | Axial CPU ms (before → current) |
|---|---:|---:|---:|---:|---:|
| idle | 455.764 | 455.552 | -0.212 | 37.94 | 0.4 → 0.4 |
| damage-callbacks | 459.992 | 460.524 | +0.532 | 38.15 | 52.1 → 29.9 |
| damage-single | 463.053 | 459.577 | -3.476 | 38.08 | 359.8 → 361.0 |
| damage-rows | 470.311 | 463.142 | -7.169 | 38.37 | 877.0 → 379.3 |
| damage-square | 462.846 | 468.136 | +5.290 | 38.78 | 746.8 → 368.2 |
| damage-sparse | 460.179 | 466.660 | +6.481 | 38.65 | 899.4 → 452.8 |
| damage-dense | 453.985 | 451.319 | -2.666 | 37.39 | 383.5 → 395.2 |
| pointer | 440.849 | 446.325 | +5.476 | 37.18 | 103.5 → 100.2 |
| zoom | 446.526 | 443.420 | -3.106 | 36.93 | 126.2 → 123.2 |
| **Total** | 4,113.505 | 4,114.655 | +1.150 | 37.94 | 3,548.8 → 2,210.2 |

**Decision** — Measured time was 108.419 → 108.449 seconds and both builds averaged 37.94 W. GPU energy changed by +6.243 J on the first pass and −5.093 J on the second, totaling +1.150 J (+0.028%). These measurements show no consistent GPU energy savings. Axial CPU time fell on both passes, down 37.7% overall. Two distant rows, the 4×4 grid and 64 scattered updates accounted for most of the savings. CPU time rose for 64 dense updates.

### Work saved in the same intervals

Updating two distant rows on one Surface used to upload and redraw the unchanged area between them. Axial now keeps the regions separate through composition. For a reusable SHM image, it packs the regions into one buffer and issues one GPU copy command. Drawing each region separately increased draw calls from 2 to 16 per frame for the 4×4 grid and 64 scattered updates.

| Update | Change in bytes uploaded | Change in pixels redrawn | Mean GPU time per frame in µs (before → current) |
|---|---:|---:|---:|
| One row | 0% | 0% | 15.0 → 16.4 |
| Two distant rows | −93.5% | −92.9% | 146.3 → 22.5 |
| 4×4 grid | −98.3% | −98.0% | 113.6 → 16.8 |
| 64 scattered | −85.3% | −83.9% | 151.2 → 37.3 |
| 64 dense | −7.7% | 0% | 19.8 → 20.1 |

Each row covers 720 frames per build. Across all nine workloads, submissions went from 5,035 to 5,036, uploads from 6.23 to 0.68 GB and pixels redrawn from 2.229 to 0.849 billion. GPU timestamp intervals totaled 353.5 → 112.8 ms, saving about 0.24 seconds of GPU work over roughly 108 seconds of measurements. Zoom changed nearly the entire screen and averaged 34.3 → 34.3 µs on the GPU. Savings depend on the distribution of updates.

<a id="capture"></a>
## 6. Capture copy regions (`opt/capture-damage`)

The same capture client compared one bounding rectangle (`82c4046`) with multiple rectangles (`89fff6a`). Both builds used the DRM `XR24` format for DMA-BUF. [capture-rows](guide/testing.md#comparing-performance) ran in Release on an RTX 4070 SUPER at 1280×720, 60 Hz, headless. After the first capture, warm-up and 120 ms idle, each interval covered 60 updates × 5 loops starting at resume. Run order was before, after, after, before.

Both builds redrew 55,000 px for the two rows. The old copy included the unchanged gap and covered 777,500 px. Passing separate regions in one command reduced all three modes from **3,110,000 to 220,000 B per capture (−92.9%)**. A separate single-row control used 110,000 B in both builds over two runs of 60 captures each.

| Mode | GPU p95 µs for submissions with copies (before → after, two runs each) | Whole GPU energy in J (before → after, two intervals combined) |
|---|---:|---:|
| SHM | 225.7 / 231.5 → 50.0 / 48.0 | 384.285 → 376.392 |
| DMA-BUF | 67.9 / 72.6 → 49.3 / 59.2 | 383.899 → 382.437 |
| DMA-BUF + AV1 | 62.0 / 65.6 → 45.0 / 52.2 | 389.975 → 388.651 |

The GPU timing includes composition. Separately, average elapsed time per AV1 encoder call increased from 1.695 / 1.658 to 1.720 / 1.801 ms. Networking and decoding were outside the test. NVML totals for all three modes were 1,158.159 → 1,147.480 J (−0.9%). Small differences between DMA-BUF and AV1 runs leave the power benefit uncertain. The main reasons to consider this change are reduced SHM transfer volume and GPU time.

Readback regions matched the corresponding pixels of a full capture, including rotated outputs. A separate headless check alternated two padded SHM buffers and submitted a wrong-sized buffer for rejection partway through. All nine captures matched the full frame and preserved row padding. Destination-only corruption was repaired while damage events after the first capture covered only the two source rows. Live Portal, RD receiver and lock transitions still need checking.

With another Viewport of the same size present, each scoped capture connection advertised exactly one `wl_output`. One session alternated two XR24 DMA-BUFs. Alternating one and two scene updates per capture prevented stale pixels from matching by coincidence. On the fifth request the client destroyed the frame immediately after flushing and requested a full replacement. For nine captures in each cursor mode, every RGB pixel read through Vulkan matched a full SHM capture in the same mode. The opposite mode differed by 187 pixels. The test did not establish whether a GPU transfer was active at destruction.

<a id="draw-order"></a>
## 7. Separating DrawItem content changes from paint order changes (#128, prototype)

Raising the backmost of ten non-overlapping windows changed every index in the list. Only the old and new focus borders changed color. The baseline reported **614,400 px** of damage. Detecting a swap of two contiguous blocks reduced that to **4,064 px**. The CPU time per update fell from 4,432 ns to 1,652 ns.

### Matching the lists

1. In [Layer::update](../../crates/axial-renderer/src/damage.rs), skip the unchanged suffix and prefix, then pair items with matching rectangles at both ends of the remaining lists. A rectangle identifies a candidate for comparison. For each pair, check for unchanged content, try a partial update from texture history, then invalidate both old and new bounds if needed.
2. If the remaining lists have equal lengths, try one split at the first occurrence of the new leading rectangle in the old list. Given old blocks `X Y`, compare the corresponding contents in `Y X` order only if every rectangle matches the new list. Keep the actual paint order intact.
3. Order within each block is unchanged, so only overlaps between blocks can be affected by the swap. Round bounds outwards to whole pixels within the output. Take the bounding box of the block with fewer items and add its intersections with each rectangle in the other block to the damage. This can include gaps inside the box.
4. If the swap fails to match or either remaining block contains Blur or Transition, use the existing positional comparison and insertion/removal handling. Keep time-dependent invalidation, blur dependency expansion and independent cursor history.

Matching takes O(n) time and O(1) extra space. Repeated rectangles can make the first split miss a valid swap. Reversing every window or moving another item during a focus change also showed no savings. The ID prototype reduced damage in those cases. Even with unique IDs supplied up front, constructing a `HashMap` and checking inverted pairs on every update cost extra CPU time.

### Seven methods on a focus change

| Method | Damage in px | CPU ns/update |
|---|---:|---:|
| Baseline index comparison | 614,400 | 4,432 |
| Greedy match with 8-item lookahead | 63,472 | 1,368 |
| Match rectangles at both ends only | 614,400 | 4,405 |
| Match both ends and swap two blocks | 4,064 | 1,652 |
| Hold up to 8 unmatched old items | 4,064 | 6,086 |
| Detect a moved subsequence | 4,064 | 1,852 |
| Match by ID and check inverted pairs | 4,064 | 6,755 |

### Conditions and all 20 cases

A single CPU benchmark binary used the drawing items, damage calculation and history from `a8aa3d5`, omitting GPU resources. It ran on logical CPU 20 of a Core Ultra 9 285K, compiled with rustc 1.100.1 and `-C opt-level=3 -C target-cpu=native`.

- The virtual output was 3840×2160. The default scene had ten 320×192 windows in a row with 32 px gaps and four 2 px border items per window. The 80-window case used ten columns and eight rows. Insertion and removal involved one bordered window immediately after the first window. A patch updated 16×16 px in a separate texture.
- Timing covered `Layer::update` after preparing the previous snapshot. Each interval used ten batches of 64 updates, or four batches of 16 for 80 windows. Each run rotated the method order across seven intervals and took the median. The tables report the median of three runs.
- Pixel counts sum the area of the current generation’s `Region`. This prototype did not measure accumulated damage for older targets, whole-frame time, GPU time or energy. See the [renderer comparison](#draw-order-gpu).

| Case | Baseline px | Two blocks px | ID px | Baseline ns | Two blocks ns | ID ns |
|---|---:|---:|---:|---:|---:|---:|
| Raise, no borders | 614,400 | 0 | 0 | 836 | 167 | 486 |
| Undo raise, no borders | 614,400 | 0 | 0 | 758 | 167 | 484 |
| No borders, 32 px overlap | 559,104 | 6,144 | 6,144 | 600 | 189 | 513 |
| Raise, unchanged borders | 614,400 | 0 | 0 | 4,460 | 1,102 | 6,684 |
| Focus change | 614,400 | 4,064 | 4,064 | 4,432 | 1,652 | 6,755 |
| Undo focus change | 614,400 | 4,064 | 4,064 | 3,792 | 1,647 | 3,338 |
| Focus, 32 px overlap | 559,104 | 63,472 | 63,472 | 3,184 | 1,695 | 6,884 |
| Focus, 7 child items | 614,400 | 4,064 | 4,064 | 4,617 | 1,800 | 13,158 |
| Focus, 16 child items | 614,400 | 4,064 | 4,064 | 5,453 | 1,982 | 21,151 |
| No changes | 0 | 0 | 0 | 569 | 568 | 567 |
| 16×16 patch | 324 | 324 | 324 | 1,150 | 1,117 | 1,157 |
| Insert 5 items | 61,440 | 61,440 | 61,440 | 1,017 | 1,020 | 1,003 |
| Remove 5 items + patch | 614,400 | 61,764 | 61,764 | 3,954 | 1,327 | 6,504 |
| Insert 5 items + patch | 614,400 | 61,764 | 61,764 | 3,526 | 1,354 | 2,190 |
| Focus + patch | 614,400 | 4,388 | 4,388 | 4,413 | 1,965 | 7,063 |
| Above + move another item 1 px | 614,720 | 614,720 | 66,148 | 4,421 | 4,436 | 7,050 |
| Swap windows 2 and 9 | 122,880 | 122,880 | 0 | 1,316 | 1,350 | 8,361 |
| Reverse all windows | 614,400 | 614,400 | 0 | 4,762 | 4,776 | 24,890 |
| Shift all items 1 px right | 616,320 | 616,320 | 616,320 | 4,513 | 4,477 | 5,437 |
| Focus, 80 windows | 5,242,880 | 4,064 | 4,064 | 57,533 | 10,190 | 82,773 |

### Checking for missed changes

A 12-pixel one-dimensional model used five item types, including different colors in identical rectangles and a simplified blur with a two-pixel radius. Lists of length 0–4 with repetition gave 781 lists and 609,961 transitions. Both methods covered every changed reference pixel. The prototype covered fewer pixels in 6,822 cases, the same number in 603,139 and more in zero. Running the same transitions through the implemented `Frame::capture_damage` also found zero missed changes.

<a id="draw-order-gpu"></a>
## 8. Offscreen composition after paint order changes (#128)

`a8aa3d5` → `e34f32e` (`opt/draw-order-damage`). The renderer alternated between the two scene states on one target with the 4K layout from the [previous section](#draw-order). Patches updated 16×16 px of the last window. The Release binaries ran on logical CPU 20 of a Core Ultra 9 285K with an RTX 4070 SUPER and driver 620.85.02. Each case used 60 warm-up frames followed by 300 measured frames. Six paired runs alternated which binary ran first.

| Case | Redraw px | Draw calls | CPU recording p95 µs | GPU p95 µs |
|---|---:|---:|---:|---:|
| Focus change | 614,400 → 4,064 | 50 → 16 | 20.55 → 12.49 | 9.14 → 4.56 |
| Focus, 32 px overlap | 559,104 → 63,472 | 50 → 22 | 12.03 → 11.39 | 8.58 → 4.54 |
| Raise, unchanged borders | 614,400 → 0 | 50 → 0 | 20.55 → 3.21 | 9.15 → 0.06 |
| Insert/remove + patch | 614,400 → 61,764 | 47.5 → 3.5 | 20.42 → 7.21 | 11.14 → 5.89 |
| Patch only | 324 → 324 | 1 → 1 | 5.41 → 5.44 | 5.07 → 5.06 |
| Shift all items 1 px | 616,320 → 616,320 | 50 → 50 | 20.68 → 20.73 | 9.47 → 9.49 |
| Reverse all windows | 614,400 → 614,400 | 50 → 50 | 20.97 → 21.06 | 9.10 → 9.18 |
| Focus, 80 windows | 5,242,880 → 4,064 | 400 → 16 | 121.59 → 30.80 | 42.18 → 4.48 |

Each column reports the median of six runs. Per run, pixels and draw calls are frame averages and times are p95. CPU timing spans composition preparation through command recording. GPU timing uses timestamp queries. Both times decreased in all six pairs for focus changes. A patch alone, a pan and a full reversal produced the same redraw areas and showed no speedup.

The [offscreen suite](../../crates/axial-renderer/examples/offscreen.rs) exercised translucent overlap, different colors at identical bounds, targets of different ages, simultaneous insertion and recoloring, and reordering an item with disjoint blur regions. Every pixel matched a full repaint in all four orientations. Timing runs disabled readback and validation. The change was adopted to prevent excessive redraws. Input-to-presentation latency and energy remain unmeasured.

<a id="occlusion-wm"></a>

## Occlusion culling in the WM

Compared `003c914` on `dev` with `533f18c` on `opt/occlusion-wm` in Release on an RTX 4070 SUPER, driver 620.85.02. Each frame sums three virtual 4K cameras. CPU p95 includes composition preparation and command recording. GPU time and draw calls are frame averages. Each entry is the median of six runs with counterbalanced order, 32 warm-up frames and 480 measured frames per run.

| Offscreen workload | CPU recording p95 (µs) | GPU (µs) | Draw calls |
|---|---:|---:|---:|
| Update 1 of 8 | 8.18 → 7.03 | 34.43 → 23.49 | 18 → 3 |
| Update 22 of 64 | 30.69 → 25.63 | 225.93 → 55.04 | 184 → 63 |
| Update all 64 | 37.03 → 34.00 | 225.87 → 225.64 | 184 → 184 |
| Pan over 64 fixed items | 41.81 → 34.42 | 221.44 → 220.60 | 184 → 181.5 |
| Update 8 of 24 rounded items | 16.99 → 22.19 | 94.07 → 53.80 | 60 → 83 |
| Checkerboard updates on 64 of 128 | 60.06 → 65.15 | 282.78 → 137.97 | 368 → 264 |
| Custom border, blur and translucent fade | 88.42 → 35.29 | 402.77 → 108.01 | 193 → 92 |
| All updates behind an opaque cover | 75.74 → 10.15 | 343.09 → 0.17 | 190 → 0 |

**Window motion in the WM.** A headless session moved the topmost of 24 overlapping Wayland Windows back and forth. Images matched at seven positions in three views, including a negative origin and 0.75 scale, in all six pairs of runs. Excluding captures on the primary view, draw calls averaged 71.7 → 45.1 and GPU time averaged 73.10 → 62.05 µs. CPU recording rose from 127.21 to 139.29 µs on average and from 236.22 to 242.20 µs at p95. Individual p95 values for the integrated version ranged from 213 to 320 µs.

**Assessment.** Hidden content updates saw the largest gains. GPU time barely changed when every item updated. Rounded corners and scattered updates increased CPU cost. Physical display latency and energy consumption remain unmeasured.

The workloads came from `experiments/world_views.rs` and `experiments/move/uhd` at `652a4ff`. The integrated version passed each camera’s projected list and a shared `&mut Occlusion` to `prepare_view`. The content and effects suites each matched full composition for 10 cases × 16 frames × 3 views. The [GPU regression suite](../../crates/axial-renderer/examples/offscreen.rs) checks complete occlusion, exposure and the blur sampling edge in all four rotations.

<a id="occlusion-shm"></a>

### SHM updates under occlusion and energy use

When a window is completely covered, its changed pixels can remain pending indefinitely. The first integration at `533f18c` allocated a new image on each subsequent commit and copied 442,368,000 B on the CPU for 120 row updates. At `15e0273`, the renderer repacks pending and current regions from the latest SHM buffer. Repeated updates to the same row require 11,980,800 B. A pending initial upload still covers the entire image, and updates to different locations can increase the copy area.

**Conditions.** `003c914` on `dev` → `15e0273`. Same GPU and driver as above, Release, headless at 60 Hz. Four runs per version in two ABBA cycles, reversing scenario order on each run. Values are medians per version. CPU is total Axial process time over the interval. GPU and completion notification are per-run p95 values. Notification spans submission to the CPU observing GPU completion. NVML measures the whole GPU board, including the concurrent desktop.

| Scenario | CPU (ms) | GPU (µs) | Notification (µs) | Draw calls | Energy (J) |
|---|---:|---:|---:|---:|---:|
| Fully covered row updates | 85.56 → 63.74 | 10.13 → 0.16 | 416 → 355 | 240 → 0 | 83.61 → 83.86 |
| 64 scattered updates, rounded window covering the right half | 124.59 → 111.67 | 32.35 → 26.64 | 406 → 396 | 3,000 → 960 | 83.26 → 83.59 |
| Uncovered row updates | 83.95 → 84.79 | 9.82 → 9.82 | 399 → 400 | 120 → 120 | 83.24 → 83.47 |
| 4K, moving the front window of 24 | 89.73 → 92.45 | 301.02 → 265.86 | 799 → 787 | 7,572 → 4,699 | 147.61 → 144.72 |
| Frame callbacks only | 25.55 → 25.61 | — | — | 0 → 0 | 83.76 → 83.83 |
| Idle | 0.23 → 0.21 | — | — | 0 → 0 | 83.50 → 83.58 |

- The [benchmarks](guide/testing.md#comparing-performance) were `damage-occluded`, `damage-overlap`, `damage-single`, `damage-callbacks` and `idle` at 1280×720 with 120 iterations after warm-up or two seconds at idle. Motion used the above `experiments/move/uhd` without image captures, visiting seven positions at 170 ms intervals three times. Only the primary view submitted work, 114 times per run.
- Full occlusion reduced CPU time and notification p95 in all four pairs. GPU uploads fell from 11,980,800 B to zero. There were still 120 submissions with no draw calls. Idle had no wakeups. Callback-only runs recorded 239 Wayland and deadline wakeups. Both had zero submissions.
- GPU p95 improved in every pair for partial coverage and motion. Motion CPU recording p95 rose from 255 to 264 µs. Notification p95 differences varied from −120 to +91 µs for partial coverage and −59 to +61 µs for motion.

**Decision.** Keep the change for reduced transfer and drawing under occlusion. Across 24 intervals per version, board energy was 2,260.17 → 2,254.77 J over about 54.4 seconds each. Paired energy differences changed sign in every scenario, so energy savings remain unconfirmed. Access to CPU package energy was unavailable. Latency to a physical display remains unmeasured.

<a id="occlusion-argb"></a>

### Opaque regions on ARGB surfaces

On an RTX 4070 SUPER with a development build running headless at 1280×720 and 60 Hz, we replaced the foreground client in `damage-occluded` with Axial Settings. The Wayland trace confirmed an ARGB DMA-BUF and a full-surface `set_opaque_region`. The SHM client behind it updated an 880×500 px rectangle at (200, 110) 30 times.

At `1c3b758`, each update redrew 442,764 px, uploaded 1,760,000 B and issued 6 draw calls. With the declared opaque region included in occlusion culling, all three counts fell to zero on every update. Both runs still submitted 30 times. Video decoding and power consumption were outside this measurement.

<a id="skip-empty-submit"></a>

### Skipping submissions when the displayed revision matches

Under the same conditions, we compared `fb7a051` with the [displayed revision check](frames.md#rendering-demand-and-event-loop). With full coverage, GPU submissions fell from 30 to 0 and all 30 frame callbacks arrived. Both runs recorded 90 event loop wakeups. Moving Settings 640 px to the right restored 30 submissions with 221,382 pixels redrawn per update in both builds. Readback after uncovering the client showed the latest color committed while hidden.

The [standard release benchmarks](guide/testing.md#comparing-performance) ran 120 updates each. Full coverage (`damage-occluded`) and callbacks alone (`damage-callbacks`) produced zero GPU submissions. Partial coverage (`damage-overlap`) and an uncovered window (`damage-single`) produced 120 each. Under full coverage, the CPU still copied 11,980,800 B from SHM.

<a id="browser-occlusion"></a>

### Edge video behind Axial Settings

RTX 4070 SUPER, headless at 60 Hz. A regular Edge Dev tab looped the bundled video. Axial Settings covered the browser at the same position and size. These checks counted updates. They did not measure execution time or energy.

- **Presentation feedback.** At 3840×2160 over 1.5 s per phase, the installed v0.2.3 submitted 90 frames with zero redrawn pixels under full coverage. The fix produced 89 inspections and zero submissions. Moving Settings 960 px to the right redrew 796,427 px per submission. Removing the cover redrew 1,592,854 px.
- **Blur order.** At 1600×960 over 1.2 s per phase, enabling blur behind the browser and `debug damage` produced 72 submissions of 965,028 px each under full coverage with only the feedback fix. Allowing the cover to hide video drawn after the blur reduced submissions to zero.

The [regression test](../../tests/cases/browser-occlusion/test.py) checks both paths at the smaller resolution. Physical output needs a separate check.

<a id="blur-resolution"></a>
## Background blur resolution and GPU time

The [benchmark](../../crates/axial-renderer/examples/blur.rs) redraws a 3840×2160 background every frame and blurs either a 3040×64 panel near the top or the entire output. The baseline uses the renderer at `4641cec`. The `opt/blur-resolution` branch isolates blur in its own pipeline and copies only the required backdrop. It uses 25 taps at full resolution for 4 px. The per-axis resolutions for 8, 32 and 512 px are 1/2, 1/8 and 1/128.

GPU time in ms for a release build. Each run discards 20 warm-up frames and takes the p95 of 100 frames. The table shows the median of three runs, including background rendering, copies, downsampling, filtering and recomposition. The test excludes display presentation, readback and power measurements.

| Radius | RTX 4070 SUPER full | Intel Graphics (ARL) full | RTX panel | Intel panel |
|---|---:|---:|---:|---:|
| 1 px | 0.502 → 0.453 | 4.209 → 3.573 | 0.306 → 0.165 | 2.153 → 1.016 |
| 2 px | 0.660 → 0.467 | 6.498 → 4.265 | 0.315 → 0.165 | 2.193 → 1.030 |
| 4 px | 1.437 → 0.663 | 14.641 → 6.575 | 0.333 → 0.169 | 2.401 → 1.088 |
| 8 px | 4.373 → 0.454 | 42.913 → 4.570 | 0.406 → 0.170 | 3.105 → 1.059 |
| 32 px | 0.372 | 3.193 | 0.171 | 1.048 |
| 512 px | 0.372 | 3.119 | 0.213 | 1.602 |

Arrows show baseline → new. The baseline stopped at 8 px. At 512 px even a narrow panel requires a larger backdrop copy and more downsampling work. Specify the render node for the GPU you want to test.

```sh
cargo run --release --locked -p axial-renderer --example blur -- /dev/dri/renderD128 1 2 4 8 32 512
```

<a id="avoided-work"></a>

## Work avoided per update (#140–#146)

RTX 4070 SUPER, release build, headless 1280×720 at 60 Hz. Each comparison uses the preceding version as its baseline. CPU times are median totals for the Axial process pinned to logical CPU 19. Operation counts came from separate runs. Energy and physical presentation latency were not measured.

| 120 updates of 1248×20 px | SHM bytes copied | CPU time (ms) | GPU submissions |
|---|---:|---:|---:|
| Visible, fixed band `damage-single` | 11,980,800 → 11,980,800 | 57.9 → 59.7 | 120 → 120 |
| Hidden, fixed band `damage-occluded` | 11,980,800 → 11,980,800 | 31.6 → 34.8 | 0 → 0 |
| Hidden, alternating `damage-cycle-2` | 23,961,600 → 11,980,800 | 36.6 → 32.9 | 0 → 0 |
| Hidden, cycling `damage-cycle-16` | 191,093,760 → 17,372,160 | 77.4 → 41.7 | 0 → 0 |

Four runs for fixed bands and three for cycling bands. The clear improvement was in repeated updates to different bands pending upload. Peak renderer buffer allocation stayed at 225,024 B in the visible case and changed from 3,265,440 to 3,165,600 B with 16 bands. The [reveal test](../../tests/cases/shm-reveal/test.py) compared all pixels, including partially overlapping bands.

- 120 callback-only requests required zero UV calculations and zero GPU submissions. For 60 pointer moves, surface tree traversals fell from 480 to 300 with one window and from 4,829 to 2,471 with one visible window out of ten. Median CPU times across three runs were 27.7 → 24.7 ms and 32.5 → 31.6 ms respectively.
- With WMC open, 120 pixel updates caused zero list rebuilds. A title change alone triggered one.
- The 4K [offscreen comparison](../../crates/axial-renderer/examples/offscreen.rs) generated 12,157 → 8,034 placements and matched full rendering. Median CPU times over three runs were 87.5 → 80.6 ms for `damage-overlap` and 28.1 → 31.7 ms for full occlusion. Run-to-run variation prevents a general CPU performance conclusion.
- Two comparisons of eight 20 ms MCP waits on a static 4K image used 70 → 0–10 ms of MCP process CPU time at 10 ms resolution. RSS after the waits fell from about 82 to 32 MB. The retained Base64 PNG size depends on image content. The PNG was 125,937 B in this case.
- Six Vulkan Video frames at 640×480 and 350 kbit/s triggered one retry. CPU readback fell from 142,313 to 114,957 B. At 500 kbit/s there were no retries and byte counts were identical. Both runs decoded successfully after a dropped frame. End-to-end RD measurements remain separate.
