# Remote Desktop

[日本語](../../jp/guide/remote-desktop.md) · [User Guide](../guide.md) · [Known issues and workarounds](workarounds.md)

[RD](../remote-desktop.md) requires AV1 hardware encoding with Vulkan Video on the host and AV1 hardware decoding on the client. Linux clients use Vulkan Video. Windows clients use D3D11 Video. To build for Windows, install the Rust MSVC toolchain, Visual Studio C++ Build Tools, and Windows SDK. Slang is not required for the Windows client.

Download `axial-rd-client.exe` for Windows x64 or `axial-rd-client-linux-x86_64` for Linux x86_64 from [Releases](https://github.com/371tti/axial/releases). In PowerShell, run `.\axial-rd-client.exe alice@192.168.1.10`. On Linux, run `chmod +x axial-rd-client-linux-x86_64` followed by `./axial-rd-client-linux-x86_64 alice@192.168.1.10`.

The [prebuilt package](../guide.md) includes both the server and client. In the examples below, replace `cargo run -p axial-rd-server --` with `axial-rd-server` and the client’s `cargo run … --` prefix with `axial-rd-client`.

## Host Setup

On the host, run `cargo run -p axial-rd-server -- passwd alice` to register an account or change its password for the first time. No reset is needed if an account is already registered. To start the server automatically, set the following in `~/.config/axial/config.yaml` and restart Axial.

```yaml
capture: true
rd_server: 192.168.1.10
```

Specify the host's listening IP. `127.0.0.1` listens on the same PC. `0.0.0.0` listens on all IPv4 interfaces. The default `rd_server: null` does not start the server automatically. To start it manually, run `cargo run -p axial-rd-server -- 192.168.1.10` after Axial starts.

`./run.sh` and `./install.sh` build the compositor and server together. A server started automatically exits when Axial exits.

Connections to independent Viewports continue while the [screen is locked](sharing.md#screen-locking).

## Connect from a Client

Specify the server address from the client. On first connection, confirm that the SHA-256 fingerprints match on both sides, then enter `yes`.

```sh
cargo run -p axial-rd-client -- alice@192.168.1.10 --list
cargo run -p axial-rd-client -- alice@192.168.1.10 --probe --size 1920x1080
cargo run -p axial-rd-client --release -- alice@192.168.1.10
cargo run -p axial-rd-client --release -- alice@192.168.1.10 --viewport DP-5-Viewport --view-only
```

A new connection uses the resolution of your primary monitor, or the first monitor if no primary is defined. Odd dimensions round down by one pixel. Use an option such as `--size 1920x1080` to override this or if your display exceeds the AV1 limits. `--viewport` keeps the shared resolution. `--probe` runs without a window and defaults to 1920×1080.

**Press Ctrl + Alt + Esc to return to your local desktop.** The connection stays open and the window is minimized. Selecting the window again restores fullscreen. To disconnect, minimize the window and close it from the taskbar or similar.

In a fullscreen interactive connection, relative mouse or trackpad movement is sent to the remote host. On Windows, while the client is foregrounded, the left and right Windows keys are sent as the corresponding Super keys, and Alt + Tab and Alt + F4 are also sent to the remote host. Some keys remain local when reserved by the OS or WM, or when the environment does not allow input capture. If the local machine is also running Axial, update the compositor as well.

On Windows, run with `--stats` and wait for `keyboard: foreground grab active (DirectInput buffered)`. Hold a Windows key before trying other keys. With the default bindings the remote grid should appear, and releasing the key should leave the local Start menu closed. Check that `Home + Enter` opens a remote terminal. Keys without a remote equivalent are suppressed locally and reported as `unmapped key suppressed locally` with `--stats`. If keyboard capture cannot start, the client exits with an error. Windows handles `Ctrl + Alt + Delete` locally.

The Windows client detects physical key positions whenever it regains focus. It leaves the [remote keyboard settings](settings.md) unchanged. With Japanese layouts on both ends, check that the two keys to the right of P type `@` and `[` in a remote terminal and that the keys below type `:` and `]`. If Fcitx5 uses the half-width/full-width key as its trigger, check that it toggles Japanese input.

## Image Quality and Bandwidth

The defaults target 5 Mbps of video at up to 30 fps on a roughly 6 Mbps connection. This leaves room for network headers and input. The encoder increases compression during motion. If frames are still too large, the update rate drops. If scrolling at 4K feels slow, try `--size 1920x1080`.

Use the following command to select the defaults for this session even if your existing `rd.yaml` still forces maximum quality.

```sh
cargo run --release -p axial-rd-client -- alice@192.168.1.10 --bitrate 5M --fps 30 --max-q-index 200 --stats
```

On a fast LAN, use the following settings to prioritize maximum quality.

```sh
cargo run --release -p axial-rd-client -- alice@192.168.1.10 --bitrate 100M --fps 60 --max-q-index 1 --stats
```

| Client option | Range and effect |
|---|---|
| `--bitrate` | 500K–500M bps. Specify integer bps, K, or M. The target is lowered when queued data grows and restored to the requested value after congestion clears. |
| `--fps` | 1–240. Maximum update rate. At the same bandwidth, lowering it allows more data per frame. |
| `--max-q-index` | 1–220. `1` locks to the highest quality. Higher limits allow stronger compression when bandwidth is scarce. |

AV1 encodes differences from the latest keyframe. Even at highest quality, it uses 8-bit 4:2:0, so fine colored text may look blurred.

Options apply only to this connection. Unspecified values inherit the server's `rd.yaml` settings. The opening `target ceiling` limits the video target. It does not measure available bandwidth.

### When throughput falls short

Connect with e.g. `--bitrate 80M --stats` and scroll the same screen for several seconds. Reports appear about once per second.

- `UDP` counts all incoming UDP payloads for this connection. `AV1` and fps count video frames assembled during the interval. Compare several seconds because frames can span intervals.
- `incomplete` counts partially received frames superseded by a newer frame before assembly finished. It excludes frames with no received fragments. High UDP with low AV1 and many incomplete frames suggests missing or late fragments.
- `Qavg` is the mean Q-index of completed frames. Higher values indicate stronger compression. A dash means no frames completed. `RTT` is the smoothed QUIC round-trip time.
- `SCT=enabled/completed` and `IntraBC=enabled` count frames whose headers permit each tool. They do not count blocks that used the tool. Update both server and client for the new header format.
- Zero video traffic is normal on a static screen. If UDP is also low during continuous motion, see the [server statistics](#server-defaults) and [simulated path comparison](../rd-performance.md).

## Connection and Disconnection

`--probe` reports the control round-trip time, decodes and color-converts the first frame on the GPU, then disconnects. A normal connection disconnects when its window is closed. By default, it creates an independent temporary Viewport. `--viewport` shares an existing camera. Add `--view-only` to avoid using a Seat. If the server is started manually without a listening IP, it uses 127.0.0.1. The default port is UDP 4433. If you change `port` in `~/.config/axial/rd.yaml`, also specify `--port` on the client. Only when replacing the server key, confirm the replacement and specify `--forget` for the same destination, then verify the key again on the next connection.

## Diagnosing Video and Input

If no video appears, run `--probe` at the same resolution to see whether decoding works without opening a window. No image is saved. If successful, replace `--probe` with `--stats` and verify actual display. `video GPU` identifies the GPU in use.

- On Windows, `probe: D3D11 AV1` reports the value ranges of decoded YUV and converted RGB from a maximum 64×64-pixel region at the center of the screen. If every YUV value is 0, diagnosis has failed.
- On Linux, `probe: decode status` samples 64×64 points across the screen and reports YUV and RGB value ranges. It prints `unsupported` if the driver cannot provide decode status.

If input is slow, add `--stats` to an interactive connection. For example, connect with `cargo run -p axial-rd-client --release -- alice@192.168.1.10 --stats` and move the pointer for a few seconds. During input, the terminal prints approximately once per second `input number queued=count total=count keyboard=count keyboard_received=count keyboard_down=count`, followed by `acknowledged` with the same number. The latter is round-trip time until the server finishes processing input for the Seat. It does not include application response or screen update time.

The `keyboard` counter totals key presses and releases queued for the server. The `keyboard_received` counter counts events received by the client before translation. Neither records which keys were used.

To diagnose the half-width/full-width key, move the pointer to establish a baseline. Press and release only that key, wait one second, then move the pointer again. On Windows, `kanji` in the capture startup log shows how DirectInput classifies the half-width/full-width key.

For a dedicated mode key, an increase of one in `keyboard_down` (presses queued) and two in `keyboard` indicates one press and one release. Check several taps in the same session.

| `kanji` | Change in `keyboard_received` | `keyboard_down` | `keyboard` |
|---|---:|---:|---:|
| `button` (regular) | +1 or +2 | +1 | +2 |
| `toggle` (state changes only) | +1 | +1 | +2 |
| `absent` (no dedicated key) | Device dependent | Device dependent | Device dependent |

If neither changes, check local input capture. If only the received count changes, check key translation. If both change, check the key mapping, remote IME and application.

## Server Defaults

The following values can be specified in `rd.yaml`. They are used when omitted. With `stats: true`, the server reports FPS, current target bitrate (`target`), actual UDP throughput (`UDP`), recent packet loss (`lost`), cumulative skipped sends (`dropped`), queued data before sending (`queue`), round-trip time, and cumulative CPU time during video transmission. On a static screen or cursor-only updates, traffic may be far below the target bitrate.

```yaml
port: 4433
fps: 30
bitrate: 5000000
max_q_index: 200
stats: false
```
