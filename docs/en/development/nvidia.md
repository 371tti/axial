# NVIDIA command buffer reset workaround

[Damage and composition](rendering.md) · [Statistics and benchmarks](performance.md)

When the [Vulkan driver ID](../../../crates/axial-renderer/src/device.rs) is `NVIDIA_PROPRIETARY`, Axial sets `SIMULTANEOUS_USE` when recording commands. This reduces the CPU time spent in `vkResetCommandBuffer` before the next recording. The flag may disable a driver optimization, but the internal cause is unknown.

Axial still waits for [fence completion](../../../crates/axial-renderer/src/completion.rs) before reusing a command buffer. It never submits the same buffer concurrently. When [recorded commands match](../../../crates/axial-renderer/src/commands.rs), Axial skips the reset entirely.

## Effect of the flag

The [Axial measurements from 2026-12-28](../../assets/nvidia-reset-2026-12-28.csv) used Chromium scrolling at 4K and 165 Hz on a GeForce RTX 4070 SUPER with driver 620.85.02. A test Vulkan layer changed only the recording flag from `ONE_TIME_SUBMIT` to `SIMULTANEOUS_USE`. Each submission used a fresh recording.

| Metric | Before | After |
|---|---:|---:|
| Mean reset CPU time | 71.31 µs | 2.48 µs |
| Reset CPU time p95 | 148.89 µs | 3.38 µs |
| Resets taking at least 50 µs | 433 / 744 | 0 / 744 |
| Axial CPU time per update | 235.38 µs | 148.14 µs |

Mean reset CPU time fell **96.5%** and total Axial CPU time per update fell **37.1%**. Three runs measured individual API calls. Three separate runs with API timers disabled measured CPU time across all Axial threads per Chromium `requestAnimationFrame` callback. Adding the two savings would double count the reset.

## Remaining submission and completion delays

Follow-up tests on 2027-01-02 used the same GPU and driver at 4K and 165 Hz. Completion time runs from the start of submission until the host observes completion. These tests exclude input-to-display latency.

**Submission spikes.** In the scrolling test, some `vkQueueSubmit2` calls still used over 1 ms of CPU time with the workaround. A [standalone test](../../../tools/gpu-api/) ran partial updates for seven seconds followed by full updates for seven seconds. [Submissions taking at least 500 µs](../../assets/nvidia-submit-2027-01-02.csv) included calls 1,016 and 2,040 in Vulkan and 1,021 and 2,045 in OpenGL under all five load conditions. Counting test calls from initialization gives one interval of 1,024 calls for each API. A repeating cycle remains unconfirmed.

**Load and clock changes.** The [headless partial update test](../../../tests/benchmarks/damage-rows/) ran once under [each of five conditions](../../assets/nvidia-load-2027-01-02.csv) including no extra load, CPU load, intermittent GPU work, sustained GPU work, and CPU plus sustained GPU work. With no extra load, the median GPU clock fell from 2,535 MHz in the first two seconds to 210 MHz after four seconds. Median completion time rose from 318 to 1,229 µs. This interval includes queueing and notification handling, so it cannot isolate GPU wake-up time.

## Why Axial does not poll at a fixed offset

The [standalone 4K full-frame test](../../assets/nvidia-wait-2027-01-02.csv) requested a 150 µs sleep after submission returned, then polled the fence for up to about 30 µs. If the fence was still unsignaled, the test resumed the normal wait.

We recorded fresh commands for each frame and measured p50 completion time in four one-second runs. The median of those four results was 636 µs with the original flag, 629 µs with the workaround alone and 338 µs with polling added.

Over the final three seconds of one seven-second run per condition, fresh recordings took a median of 848 µs with normal waiting and 866 µs with polling. When reusing recorded commands, the median rose from 805 to 814 µs and mean CPU time spent waiting rose from 31.4 to 72.5 µs.

After driver updates, compare reset CPU time and completion time at equal update counts. Test fresh recordings and replay separately. Alternate run order and check both startup and the interval after GPU clocks drop.
