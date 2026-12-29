# Measure submission and completion separately for 4K composition

[日本語](../jp/gpu-api.md) · [Renderer command reuse](../../crates/axial-renderer/src/commands/replay.rs) · [Experiment code](../../tools/gpu-api/)

This experiment changes Vulkan recording, the number of compute kernels, and completion polling independently while compositing the same images. The December 29, 2026 prototype submitted four GPU kernels in a single queue entry. In tinygrad 0.15.0, `Tensor.__ior__` calls `assign`, writing intermediate results while packing the color channels. The [revised implementation](../../tools/gpu-api/native.py) builds the expression with `result = result | channel` and assigns only the output. The harness checks the compiled kernel count and the GPFIFO advance on each submission.

| Name | Work per frame | Comparison |
|---|---|---|
| `gl` | [OpenGL 4.5](../../tools/gpu-api/gl.c) selects the background and scissor, issues one draw, inserts a fence, flushes and waits with glClientWaitSync | Shared pixel computation |
| `vk` | [Vulkan 1.3](../../tools/gpu-api/vk.c) pre-records four background and region combinations. Reset the fence, call vkQueueSubmit2 and vkWaitForFences | Command reuse similar to the renderer |
| `vk-record` | Record the same commands on each submission | Recording cost relative to `vk` |
| `native` | [Custom API](../../tools/gpu-api/native.c) submits one compute queue entry with prepared arguments. Run one kernel and spin on the shared timeline | Separate submission from waiting |
| `native-4` | Use the original `result \|= channel` to submit four kernels in one entry | Cost of intermediate assignments relative to `native` |
| `native-sleep` | Run one kernel. Request 50 µs of sleep before each retry if incomplete | CPU time and completion detection delay relative to `native` |

The custom API uses tinygrad's NVKIface and the NVIDIA kernel module. Only offline compilation uses nvJitLink. The measured custom worker checks that it has loaded none of CUDA, NVIDIA userspace libraries, GL, EGL or Vulkan. The experiment leaves the normal power policy in place.

## Results on December 30, 2026

RTX 4070 SUPER at 4K and 165 Hz. The [CSV of all 63 trials](../assets/gpu-api-2026-12-30.csv) includes individual results. Each column shows the median of three trials in µs per frame. CPU is the process mean across all threads. Submission and waiting are calling-thread means. Completion covers wall time from submission start until completion was observed. GPU columns come from separate trials. Blank cells were unmeasured. The `empty` timing control used 19.9 µs of CPU per frame.

| Update | Method | CPU | Submit CPU | Wait CPU | Completion p50 | Completion p95 | GPU p50 | GPU p95 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Full | `gl` | 313.7 | 55.3 | 247.6 | 294.0 | 357.2 | 220.2 | 254.0 |
| Full | `vk` | 110.5 | 36.4 | 36.0 | 561.2 | 645.6 | 222.2 | 258.3 |
| Full | `vk-record` | 168.6 | 96.2 | 35.4 | 639.0 | 709.1 |  |  |
| Full | `native` | 552.8 | 3.8 | 535.2 | 475.1 | 681.8 | 451.7 | 553.7 |
| Full | `native-4` | 2,036.4 | 1.1 | 2,032.9 | 2,013.4 | 2,281.4 | 921.5 | 15,502.2 |
| Full | `native-sleep` | 39.7 | 4.3 | 23.5 | 661.5 | 1,598.4 |  |  |
| 32 rows | `gl` | 121.9 | 75.2 | 33.3 | 85.0 | 145.6 | 2.0 | 6.1 |
| 32 rows | `vk` | 97.7 | 34.6 | 27.0 | 317.4 | 398.9 | 4.8 | 8.1 |
| 32 rows | `vk-record` | 170.7 | 103.2 | 31.3 | 390.5 | 482.3 |  |  |
| 32 rows | `native` | 136.4 | 4.3 | 113.7 | 24.3 | 338.3 | 7.8 | 12.4 |
| 32 rows | `native-4` | 125.8 | 4.6 | 103.9 | 39.7 | 258.8 | 32.6 | 36.8 |
| 32 rows | `native-sleep` | 32.7 | 4.8 | 10.7 | 122.7 | 550.1 |  |  |

- **Vulkan** command reuse reduced process CPU from 168.6 to 110.5 µs for full frames and from 170.7 to 97.7 µs for strips. Most of the difference was in submission.
- **OpenGL** had a similar full-frame GPU p50 to Vulkan and the shortest completion p95. Waiting consumed 247.6 µs of CPU per full frame and 33.3 µs per strip.
- **Custom API** submission took 3.8 µs for the single-kernel full frame, but spin waiting cost 535.2 µs. Sleeping for 50 µs between polls brought process CPU down to 39.7 µs and raised completion p95 to 1,598.4 µs. Keep Vulkan command reuse in Axial. An important open question for the custom API is whether GPU completion can wake the process without continuous polling.

All runs without GPU timestamps finished within one period. The spread across trials was substantial. Full-frame CPU with `native` was 551.8, 2,969.8 and 552.8 µs. With GPU timestamps, full-frame `native-4` missed the period for 41, 79 and 0 frames out of 165 per trial. The cause of these delays is unresolved. Avoid extrapolating the instrumented timings to regular runs.

## Reproduce

The harness targets Linux x86-64, RTX 4070 SUPER, NVIDIA 620.85.02 and `/dev/dri/renderD129`. It requires Python 3, NumPy, a C compiler, pkg-config, glslc, libepoxy, GBM, EGL, libdrm, Vulkan and the validation layer. Start at the repository root.

```bash
set -euo pipefail
lab="$PWD/tools/gpu-api"
cd "$(mktemp -d /mnt/ramdisk/axial-gpu.XXXXXXXX)"
bash "$lab/compare.sh" check
# Finish all implementation work before starting the measurements.
bash "$lab/compare.sh" measure
```

`check` unpacks [two hash-pinned dependencies](../../tools/gpu-api/prepare.py) on tmpfs. For each variant it compares five frames byte for byte with NumPy references, including a strip over guard pixels, a full frame, background changes and restoration. The Vulkan validation layer runs only during this check. The script verifies hashes for sources, shared libraries and GPU binaries before and after the measurements.

## Workload and timing boundaries

The [parent process](../../tools/gpu-api/run.py) creates four 3840×2160 uncompressed block-linear ARGB8888 DMA-BUFs. It prepares the inputs with OpenGL. Two alternating backgrounds and a premultiplied foreground feed one output. Update the full frame or just the middle 32 rows using integer arithmetic per channel, `front + (back × (255 − front_alpha) + 127) / 255`. GL and Vulkan share shader sources. The custom API can process a contiguous range because the images have identical layouts and the strip starts and ends on eight-row boundaries. This technique requires different handling for arbitrary rectangles or layouts.

Run one child at a time. The [common C loop](../../tools/gpu-api/loop.c) runs at 165 Hz for four warmup frames and 165 measured frames, changing the order over three rounds. Each submission immediately enters completion handling, including the final frame. The parent verifies every output byte after each trial. Input setup, verification, Wayland, KMS and presentation are outside the measurement. This experiment does not measure compositor energy or display latency.

- Each frame in `samples.jsonl` contains start lateness, submission CPU, submission wall time, waiting CPU, elapsed time from submission start to observed completion, and the GPU interval, in ns. The last field is zero with GPU timing disabled.
- [Aggregated](../../tools/gpu-api/report.py) times in `trials.csv` are in µs. For `profile=0`, `cpu` is the child process CPU time across all threads per frame. `submit_cpu` and `wait_cpu` are calling-thread means. `elapsed_p95` covers submission start to observed completion. `past_period` counts frames exceeding one period from their scheduled start. The `empty` pacing and clock reference remains separate.
- Use `gpu_p50` and `gpu_p95` from separate `profile=1` trials. GL uses an elapsed query around the draw, Vulkan timestamps bracket rendering, and the custom API spans the start of the first kernel to the end of the last. Differences in synchronization, timestamp scope and rendering technique limit how much of the difference can be attributed to fixed driver costs.
