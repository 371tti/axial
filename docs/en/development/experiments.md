# What the experiments show

[日本語](../../jp/development/experiments.md) · [Contents](../index.md)

Each result belongs to its tested revision. [Repeat the workload](performance.md) for a current comparison.

## Track copies separately from submissions

RTX 4070 SUPER, 1280 × 720 at 60 Hz, headless. A fully hidden SHM surface received 120 updates of 1248 × 20 px. GPU submissions stayed at zero in both builds.

| Updated strip | Copied bytes | Total CPU (ms) |
|---|---:|---:|
| Same location | 11,980,800 → 11,980,800 | 31.6 → 34.8 |
| Cycle through 16 locations | 191,093,760 → 17,372,160 | 77.4 → 41.7 |

To explain the cycling case, distinguish [image age](buffers.md) from [target age](rendering.md). This test measures neither display latency nor energy. [Original results including occlusion and blur](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/en/damage-benchmarks.md)

## Waiting for 4K composition

RTX 4070 SUPER, 165 Hz, full frames, median of three runs in µs/frame. CPU includes all threads. Submit CPU covers the calling thread. Completion runs from submission start to observed completion.

| Path | CPU | Submit CPU | Completion p95 |
|---|---:|---:|---:|
| OpenGL | 313.7 | 55.3 | 357.2 |
| Vulkan, pre-recorded | 110.5 | 36.4 | 645.6 |
| Vulkan, re-recorded | 168.6 | 96.2 | 709.1 |
| Custom API, spin | 552.8 | 3.8 | 681.8 |
| Custom API, request 50 µs sleep | 39.7 | 4.3 | 1,598.4 |

The custom path makes submission cheap. Its wait strategy reverses the CPU and latency trade-off. GPU timestamps came from separate runs. [63 trials](../../assets/gpu-api-2026-12-30.csv) · [Code](../../../tools/gpu-api/) · [Reproduction](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/en/gpu-api.md)

## RD throughput and decoded frames

On `b22e764`, scrolling 1080p text over 100 Mbps with an 80 Mbps video cap and 0.5% loss yielded 5.5 decoded fps with CUBIC, 10.3 with BBR and 11.0 with a receive-rate prototype. The prototype completed 22.70 Mbps of video from 59.93 Mbps of UDP traffic. Compare incomplete frames alongside quality. [RD experiment](https://github.com/371tti/axial/blob/2adacf8cf14c78ef2dd526835073623b599e1083/docs/en/rd-performance.md) · [Video transport](../api/rd.md)
