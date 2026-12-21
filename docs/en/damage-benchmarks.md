# Damage optimization measurements

[日本語](../jp/damage-benchmarks.md) · [Design and acceptance criteria](rendering-optimization.md) · [Benchmark procedure](guide/testing.md#comparing-performance)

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
