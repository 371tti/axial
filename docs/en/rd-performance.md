# RD network and image quality study

[日本語](../jp/rd-performance.md) · [Specification](remote-desktop.md) · [Measurement guide](guide/remote-desktop.md#image-quality-and-bandwidth)

2026-12-17, Axial `9cd62ae`. We measured the effects of the video ceiling, transport loss and compression separately, keeping the cursor in the video. The cause on the user's VPN and Windows client remains unconfirmed.

## When a 100 Mbps path delivers 5 Mbps

The [server](../../crates/axial-rd-server/src/main.rs) returns a ceiling for the video target at connection time. It defaults to 5 Mbps. The [sender](../../crates/axial-rd-protocol/src/video.rs) adjusts the target from local queue occupancy before sending each frame. It does not directly measure available bandwidth. If QUIC congestion control slows transmission, that queue can grow and lower the encoder target.

With an 80 Mbps ceiling, downstream loss alone reduced completed video to **5.26 Mbps** in one experiment. Rates below are in Mbps. UDP covers the entire connection at the receiver. Video counts fully assembled frames.

| Downstream limit | Injected loss | Video ceiling | Current CUBIC UDP | Current video | Experimental BBR video |
|---:|---:|---:|---:|---:|---:|
| 100 | 0% | 80 | 79.92 | 77.31 | 77.47 |
| 100 | 0.1% | 80 | 12.30 | 11.51 | 62.44 |
| 100 | 0.5% | 80 | 5.93 | 5.26 | 23.17 |
| 6 | 0% | 5 | 5.00 | 4.81 | 4.82 |
| 6 | 0% | 80 | 6.00 | 5.73 | 0.46 |

- A localhost UDP relay serialized downstream packets, adding 40 ms of delay and pseudorandom loss. It also dropped arrivals when the queue exceeded 75 ms. Upstream traffic was unrestricted. Each condition ran once. The table averages the last 10 of 14 roughly one-second intervals. These results cannot predict link speed.
- The experiment used the actual QUIC transport, fragmentation and reassembly. Synthetic frames contained the current target in bps divided by 8 and then by 30, at up to 30 fps. It excluded capture, encoding, keyframe confirmation, decoding and presentation.
- [QUIC DATAGRAM](https://www.rfc-editor.org/rfc/rfc9221.html#section-5.2) does not retransmit lost data automatically. Even one missing fragment leaves a frame contributing zero completed bytes when a newer frame arrives. BBR helped on the faster link but caused frequent queue drops with an excessive ceiling on a 6 Mbps link. The default remains unchanged.

## Scrolling text

The same 1080p text scrolled by 8 px per frame. Raising the 5 Mbps ceiling reduced pixel error on lossless loopback.

| Video ceiling Mbps | Mean Q-index | Mean pixel error | UDP sent Mbps | Completed fps |
|---:|---:|---:|---:|---:|
| 5 | 200.00 | 3.53 | 5.13 | 6.58 |
| 20 | 186.79 | 1.72 | 19.68 | 27.90 |
| 50 | 34.48 | 0.39 | 49.60 | 28.89 |
| 80 | 15.00 | 0.18 | 64.54 | 28.99 |

- Linux, RTX 4070 SUPER, NVIDIA 620.85.02, Release, 30 fps, maximum Q of 200. We [encoded](../../crates/axial-rd-video/src/encode.rs) and decoded synthetic grayscale NV12 text and a moving rectangle. The table uses the median of three run means, discarding the first 12 of 120 frames in each run. Pixel error measures absolute differences between decoded blue and expected gray at every 31st pixel. Colored text and readability require separate checks.
- A separate transport run replayed the remaining 108 frame sizes from the first run. No sends were skipped and QUIC detected no loss. Completed fps excludes decoding and display. Static or easily compressed scenes may leave bandwidth unused.
- Next, compare UDP, AV1, incomplete frames, average Q and RTT with `--stats` during the same scrolling action on the real connection. If UDP itself is low, check the server's `target`, `lost` and `queue` as well.

## Follow-up with live AV1 encoding, transport and decoding

Using the transport at `b22e764`, the test scrolled synthetic 1080p text at 240 px/s and drew a moving cursor in the same video. The RTX 4070 SUPER encoded and decoded frames. Runs included keyframe acknowledgments and retries plus a control ping every 200 ms. They excluded display capture, presentation and Seat input. The same local relay carried the traffic. Values are medians of three 12-second runs excluding the first two seconds.

| Downstream / video ceiling Mbps | Injected loss | Current CUBIC decoded fps | BBR decoded fps | BBR with receiver feedback decoded fps |
|---|---:|---:|---:|---:|
| 100 / 80 | 0% | 28.6 | 28.5 | 28.5 |
| 100 / 80 | 0.1% | 13.2 | 22.7 | 22.6 |
| 100 / 80 | 0.5% | 5.5 | 10.3 | 11.0 |
| 6 / 5 | 0% | 7.0 | 6.9 | 6.9 |

At 0.5% loss, the current implementation received 4.93 Mbps of UDP, decoded 3.55 Mbps of video, averaged Q 194 and recorded a p95 control ping of 313 ms. With receiver feedback these figures were 59.93 Mbps, 22.70 Mbps, 15 and 56 ms. More detailed frames require more fragments. Even with feedback the receiver abandoned 163 incomplete frames in ten seconds.

### Bandwidth drop and recovery

The video ceiling stayed at 80 Mbps. Downstream capacity was 100 Mbps for 5 seconds, 6 Mbps for 7 seconds, then 100 Mbps for 10 seconds, without injected loss. Recovery time ends when 20 frames decoded after restoration first fit within one second. Stall duration measures the longest gap without a decoded frame inside the slow interval.

| Controller | Slow interval fps | Longest stall | Recovery time | Mean Q during 10 s after recovery |
|---|---:|---:|---:|---:|
| CUBIC (before fix, 2/3 completed) | 5.64 | 1.76 s | 0.99 s | 140 |
| BBR | 1.14 | 3.53 s | 1.97 s | 18 |
| BBR with receiver feedback | 7.71 | 0.69 s | 1.19 s | 60 |

The prototype reported received UDP bytes every 200 ms. When RTT rose more than 20 ms above its minimum, the sender capped its target at 80% of the received rate. With less than 8 ms of inflation and an empty queue, the target grew by 25%. Fragment pacing followed the adjusted target. This experiment combined changes and did not isolate their individual effects. Neither BBR nor this controller has been deployed.

One CUBIC run disconnected when the path MTU fell during transmission. All three runs with the same bandwidth changes completed after the fix. A separate test forced oversize errors midway through a keyframe and a prediction. Decoding resumed with a fresh keyframe ID and continued after the missing prediction.

## AV1 screen content tools

On the RTX 4070 SUPER (NVIDIA 620.85.02), we independently parsed the sequence returned by `vkGetEncodedVideoSessionParametersKHR` and the emitted frames. Forcing the tools on resulted in a sequence with the tools disabled. Per-frame selection was preserved, but none of 1,279 decoded frames (15 keys) across three bandwidth change runs permitted the tools. No compression gain was verified on this configuration.

Separately, Vulkan decoded three 640×480 grayscale images generated by libaom, including one permitting IntraBC. Every blue-channel value after RGB conversion matched the corresponding dav1d luma converted to the same range. These tools were used only for testing. Windows presentation remains unverified.
