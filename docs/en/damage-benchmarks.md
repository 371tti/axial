# Damage optimization measurements

[日本語](../jp/damage-benchmarks.md) · [Design and acceptance criteria](rendering-optimization.md) · [Benchmark procedure](guide/testing.md#comparing-performance)

**In use** — Textures and composition retain up to 16 rectangles and 8 generations. Merge overlaps, unions with no extra area, and overflow at the limit. Merging nearby inputs early remains experimental.

## Separate the outcomes

| Goal | Compare | Scope here |
|---|---|---|
| Energy | J for equal work, mean W at idle | Whole GPU through NVML. CPU package through RAPL in sections 6 and 7. Whole-system energy unmeasured |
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

<a id="cpu-energy"></a>

## 6. Measuring the CPU package and GPU together (#84)

The renderer from `d31aed8` ran in Release at 1280×720, 60 Hz, headless. We measured `package-0` of the Core Ultra 9 285K through `intel-rapl:0` and the RTX 4070 SUPER through NVML. Each workload ran three times after warm-up in a single continuous interval using `./test.sh bench --energy cpu:sudo --energy nvidia:0 --loops 3`.

| Workload | Interval s | Axial CPU ms | CPU package J | Mean W | GPU J | Mean W |
|---|---:|---:|---:|---:|---:|---:|
| damage-callbacks | 6.023 | 22.35 | 123.39 | 20.47 | 223.29 | 37.05 |
| damage-dense | 6.028 | 188.49 | 128.57 | 21.31 | 223.39 | 37.02 |
| damage-rows | 6.022 | 177.16 | 138.48 | 22.97 | 225.49 | 37.41 |
| damage-single | 6.031 | 169.97 | 127.64 | 21.16 | 227.45 | 37.68 |
| damage-sparse | 6.029 | 252.30 | 129.09 | 21.40 | 221.05 | 36.65 |
| damage-square | 6.033 | 173.93 | 123.48 | 20.46 | 223.54 | 37.04 |
| idle | 6.001 | 0.25 | 113.31 | 18.87 | 218.56 | 36.40 |
| pointer | 9.001 | 81.37 | 191.67 | 21.29 | 322.70 | 35.84 |
| zoom | 9.001 | 95.54 | 196.78 | 21.85 | 319.88 | 35.52 |
| **All intervals** | 60.170 | 1161.35 | 1272.42 | 21.14 | 2205.36 | 36.63 |

The interval column measures workload duration. Power uses each meter’s own elapsed time, totaling 60.201 s for the CPU package and 60.205 s for the GPU. Axial CPU time sums all threads in the process. The package includes other processes too. This is a single-build baseline. Repeat under the same conditions in alternating order to evaluate an optimization.

<a id="branch-energy"></a>
## 7. Comparing the optimization branches (#84)

**Preserving multiple rectangles and reusing a staging buffer reduced CPU time.** For every change, the CPU package energy difference across the common workloads changed sign when we reversed the order. These runs cannot establish an energy ranking.

We used the hardware in section 6 on 2026-12-21 with the `performance` power profile, a release build and a 1280×720 headless output at 60 Hz. The [236 intervals in execution order](../measurements/branch-energy.csv) exclude builds and warm-up. CPU ms sums CPU time across the measured process's threads. GPU ms sums execution times from GPU timestamps. Energy includes other processes. Mean W divides each meter's total J by its own total sampling time (`CPU_s` or `GPU_s`). Blank fields indicate no samples or an inapplicable metric.

### Nine common workloads

Each interval covered two consecutive repetitions of a workload from section 6 after warm-up. We rotated the starting build across workloads and reversed the build order on the second pass. Each row totals 18 intervals. Compare the single rectangle build with the multi-rectangle build. **Each subsequent change was measured independently against the multi-rectangle build.** The measurement tools in `opt/cpu-energy` and synchronization tests in `opt/texture-leases` share that build's rendering code and results.

| Build (omitting `opt/`) | Seconds | CPU ms | GPU ms | CPU J | CPU W | GPU J | GPU W |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 Rect `555ca9e` | 80.221 | 2205.9 | 230.2 | 1572.91 | 19.60 | 3028.96 | 37.74 |
| **multi-rect-damage** `d31aed8` | 80.208 | 1401.7 | 73.0 | 1573.69 | 19.61 | 3098.89 | 38.61 |
| staging-reuse `89f4227` | 80.190 | **691.4** | 69.7 | 1558.18 | 19.42 | 3060.28 | 38.14 |
| damage-premerge `cdbf5bc` | 80.219 | 1368.8 | 78.5 | 1544.11 | 19.24 | 3049.76 | 37.99 |
| reduce-render-state `eed4137` | 80.224 | 1383.5 | 73.2 | 1547.34 | 19.28 | 3055.94 | 38.07 |
| viewport-demand `9423898` | 80.222 | 1367.0 | 78.9 | 1558.51 | 19.42 | 3029.70 | 37.74 |
| local-effects `8555c67` | 80.230 | 1398.4 | 71.8 | 1561.84 | 19.46 | 3049.76 | 37.99 |
| capture-damage `9bc95fa` | 80.225 | 1389.6 | 79.4 | 1558.53 | 19.42 | 3036.47 | 37.83 |

- **Multiple rectangles** reduced uploaded data from 4.15 to 0.45 GB, CPU time by 36.5% and GPU time by 68.3%.
- **Staging reuse** reduced CPU time by another 50.7% at the same upload volume. All five image update workloads improved on both passes. For two distant rows, p95 from submission to completion notification fell from 493 / 488 to 254 / 236 µs.
- **Variability** affected the energy comparison. Staging reuse changed CPU package energy by +15.2 J on the first pass and −30.7 J on the second. In the baseline single-row workload, mean GPU power rose from 39.58 W to 51.77 W (intervals 49 and 64). The table includes every interval. As a sensitivity check, excluding that workload on both passes for both builds still gives a 47.1% CPU time reduction, but the energy differences reverse to +13.8 J for the CPU and +4.2 J for the GPU.

### Targeted trials

Each workload ran in baseline → candidate → candidate → baseline order. Arrows compare totals for two intervals per build. Workloads differ in duration and amount of work.

| Workload | CPU ms | GPU ms | CPU J | GPU J |
|---|---:|---:|---:|---:|
| damage-near | 351.8 → 372.4 | 20.5 → 17.0 | 231.4 → 234.1 | 433.2 → 438.9 |
| stack | 380.6 → 380.0 | 40.5 → 40.3 | 226.3 → 231.7 | 417.5 → 424.6 |
| pointer240 | 140.7 → 169.4 | 7.2 → 7.2 | 274.1 → 260.4 | 428.2 → 424.9 |
| capture-shm | 521.3 → 360.4 | 130.0 → 27.7 | 207.5 → 189.8 | 378.7 → 375.8 |
| capture-dmabuf | 353.3 → 334.3 | 26.0 → 22.8 | 228.8 → 216.9 | 414.4 → 382.6 |
| capture-av1 | 386.1 → 366.7 | 24.8 → 21.6 | 218.0 → 221.9 | 401.6 → 403.0 |
| blur / gap | 39.0 → 38.5 | 17.8 → 2.2 | 152.2 → 142.6 | 317.0 → 316.2 |
| blur / inside | 38.7 → 43.3 | 14.4 → 7.6 | 154.2 → 145.3 | 319.9 → 315.1 |
| blur / move | 40.0 → 41.9 | 21.4 → 16.0 | 148.0 → 143.1 | 316.6 → 319.7 |
| full-redraw-cost | 3146.7 → 3148.9 | 339.5 → 342.7 | 1201.7 → 1188.4 | 2247.9 → 2259.7 |

- **Premerging and updating snapshots in place**. We ran 720 updates per build for 64 nearby rectangles (24×24 with 4 px gaps) and for one row on the top window of a stack of 24. Premerging reduced draw calls from 16 to 8. For both trials, the CPU time difference changed sign between passes.
- **Viewport demand**. Over 12 seconds of 240 Hz input per build, layout builds unused by a submission fell from 721 to 0. Submissions went from 719 to 718. Process CPU time increased on both passes.
- **Capture**. Each mode captured two distant rows 600 times per build. Bytes per copy fell from 3,110,000 to 220,000. SHM submissions including a copy went from 224 / 224 to 51 / 50 µs GPU p95, with lower CPU package energy on both passes. Baseline DMA-BUF interval 164 reached 44.16 W mean GPU power. The AV1 GPU column covers the compositor. Encoder calls in a separate process averaged 1.77 → 1.72 ms. The trial excluded transport and decoding.
- **Blur**. The standalone renderer drew 16 regions in two columns for 480 frames per build. A moving 16×16 rectangle reduced redraw from 424,620 to 272 px in the gap and to 3,888 px inside a region. Moving the regions themselves still redrew 424,620 px.
- **Full redraw**. The `opt/full-redraw-cost` branch contains documentation only. We forced a full composition redraw in the baseline while keeping uploads unchanged. The 14 conditions covered the 4×4 and 64 scattered updates plus 2×2 and 4×4 grids with 50 / 80 / 85 / 90 / 95 / 98% coverage along each cell axis. Across 3,360 frames per build, command recording fell from 137.0 to 119.2 ms with little change in total CPU time.

<a id="branch-complexity"></a>
### Implementation complexity and benefits

Each build uses the same baseline as in section 7. The Rust diffs under `crates/*/src` follow renames, include comments and blank lines, and exclude tests. Control flow counts `if`, `match`, `let … else` and loops. Logic counts `&&` and `||`. Both show net changes measured with `syn` before macro expansion. The assessment also considers how many components and states must agree for the implementation to be correct.

| Build | Files | Added / removed | Net lines | Control flow | Logic |
|---|---:|---:|---:|---:|---:|
| multi-rect-damage | 7 | +245 / −186 | +59 | +2 | +3 |
| staging-reuse | 2 | +51 / −27 | +24 | +2 | +1 |
| damage-premerge | 1 | +18 / −2 | +16 | +2 | 0 |
| reduce-render-state | 1 | +22 / −27 | −5 | 0 | −1 |
| viewport-demand | 2 | +37 / −11 | +26 | +4 | +8 |
| local-effects | 2 | +52 / −53 | −1 | +1 | +3 |
| capture-damage | 10 | +231 / −220 | +11 | +2 | −3 |
| full-redraw-cost | 0 | 0 / 0 | 0 | 0 | 0 |

- **Candidates to keep**. Multiple rectangles affect the path from Wayland through upload, but textures and composition share a region history implementation. The renderer retains at most one staging buffer of up to 4 MiB after GPU completion. Distinguishing capacity from transfer length adds a constraint, with large CPU time savings on both passes.
- **Workload-specific candidates**. Blur adds no persistent state. It handles background changes per fragment and movement of the effect itself with one bounding box. Capture spans ten files. It must distinguish source changes from destination repairs and preserve rotation, packing and row stride. Reduced SHM transfers are the main benefit.
- **Candidates to set aside**. Premerging depends on input order and area thresholds. The snapshot change saves five lines, but updating old placements during comparison requires protecting the unchanged suffix during insertion and removal. Viewport demand adds deferred reasons per screen that interact with deadlines, flips and capture. The full redraw branch records an experiment. Its zero lines exclude any future automatic switching policy.

We checked all 15 pairs of the six rendering variants based on the multi-rectangle build with `git merge-tree`. Production code conflicts were confined to an import shared by blur and capture, and the placement update shared by blur and snapshots. The latter needs a choice between fragment coverage and bounding boxes. Combined behavior and performance remain untested.
