# Remote Desktop

[日本語](../../jp/guide/remote-desktop.md) · [User Guide](../guide.md) · [Known issues and workarounds](workarounds.md)

[Host setup](#host-setup) · [Connect](#connect-from-a-client) · [Quality and bandwidth](#image-quality-and-bandwidth) · [Diagnostics](#diagnosing-video-and-input) · [Server defaults](#server-defaults)

Remote desktop (RD) gives you a separate camera and input on the same desktop. You can also view an existing screen without controlling it. On desktop clients, press **Ctrl + Alt + Esc** to return to your local desktop and stay connected. The server and all clients must use the same protocol version (`axial-rd/7`).

For access before login, set up [RD for the login screen](greeter.md) with its own endpoint and key.

| Device | Required AV1 capability |
|---|---|
| Host running Axial | Vulkan Video encoding |
| Linux client | Vulkan Video decoding |
| Windows client | D3D11 Video decoding |
| [Android](#android) (arm64-v8a / x86_64) | MediaCodec decoding at the selected resolution |

[Both Axial installers](../guide.md) include the server and client. On another PC, you can download just the client from [Releases](https://github.com/371tti/axial/releases/latest).

<details>
<summary>Building the Windows client locally</summary>

Building the Windows client from source requires the Rust MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK. This build does not require Slang. See [protocol and video details](../remote-desktop.md).

</details>

## Host Setup

On the host, run `axial-rd-server passwd alice` to register an account or change its password. In [Remote access](settings.md#remote-access), enable the server and set the listening IP, or save the following in `~/.config/axial/config.yaml`. `capture` is enabled by default. If you previously disabled it, restart Axial after switching it back on.

```yaml
capture: true
rd_server: 192.168.1.10
```

Replace `192.168.1.10` with the host’s IP address. `127.0.0.1` listens on the same PC. `0.0.0.0` listens on all IPv4 interfaces. The default `rd_server: null` does not start the server automatically. To start it manually, run `axial-rd-server 192.168.1.10` after Axial starts.

A server started automatically exits when Axial exits.

Connections to independent Viewports continue while the [screen is locked](sharing.md#screen-locking).

## Android

**Axial RD** connects Android 10 and later phones and tablets to Axial. It uses the [host setup](#host-setup) above. Microsoft RDP servers are unsupported.

1. Select **Add PC** and enter the hostname or IP and RD username. **Advanced settings** lets you change the UDP port (default 4433), bitrate and frame rate limits.
2. **New desktop** creates an independent Viewport (1280×720 by default). **Match this screen** offers portrait and landscape sizes based on the screen dimensions and AV1 decoder capabilities. For example, a 1080×2340 phone can offer 720×1560 in portrait and 1560×720 in landscape to reduce the decoding load. For **Existing desktop**, leave the Viewport name blank to choose from a list after login. **View only** sends no input.
3. Save and tap the card. On first connection, compare the SHA-256 fingerprint with the PC before accepting its key and entering the RD password. The app never saves passwords. A key change blocks login. After checking the change on the PC, use ⋮ → **Forget server key** on the card and reconnect.
4. Slide one finger to move the pointer, tap to click or hold and drag. Tap with two fingers to right-click or slide to scroll. Pinch to magnify the image locally. When zoomed in, slide two fingers to pan.
5. Check **Viewport** at the bottom to drag the scene like a map. Pinch and pan with two fingers to zoom around their midpoint. Use the crosshair at the top to return to the origin at 1×. Anyone sharing that desktop sees the change.
6. Switch to **Window** and touch the window you want to change. Drag with one finger to move just that window. Put down a second finger and vary the horizontal and vertical distance between your fingers to change the width and height while keeping the top left fixed. Positions and sizes follow the Axial grid. Both modes work independently of PC shortcuts. Clear the checkbox to return to touchpad control.
7. Open the Android keyboard from the top toolbar. Scroll the extra row sideways for arrows and function keys. Tap a modifier such as Ctrl before a key or click to combine them. Compose Japanese text on the phone. Only committed text is sent, and the remote field must support Wayland `text-input-v3`.
8. Use the power button to disconnect. Rotation keeps the session open. Leaving the app so it is no longer visible disconnects it.

### Build the APK

On x86_64 Linux, install JDK 17 or 21, stable Rust, CMake and the Android SDK (Platform 35, Build Tools 35.0.0, NDK 27.3.13750724). Point `ANDROID_HOME` to the SDK and start at the repository root.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cd android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

## Connect from a Client

Replace `alice` and `192.168.1.10` with your account name and the host IP. On first connection, check that the SHA-256 fingerprints displayed on the host and client match before entering `yes`.

| Environment | Connect |
|---|---|
| Axial installed | `axial-rd-client alice@192.168.1.10` |
| Windows x64 (PowerShell) | `.\axial-rd-client.exe alice@192.168.1.10` |
| Standalone Linux x86_64 | Run `chmod +x axial-rd-client-linux-x86_64` once, then `./axial-rd-client-linux-x86_64 alice@192.168.1.10` |

The examples below use `axial-rd-client` as the executable name.

```sh
axial-rd-client alice@192.168.1.10 --list
axial-rd-client alice@192.168.1.10 --probe --size 1920x1080
axial-rd-client alice@192.168.1.10 --viewport DP-5-Viewport --view-only
```

A new connection uses the resolution of your primary monitor, or the first monitor if no primary is defined. Odd dimensions round down by one pixel. Use an option such as `--size 1920x1080` to override this or if your display exceeds the AV1 limits. `--viewport` keeps the shared resolution. `--probe` runs without a window and defaults to 1920×1080.

Use the usual [window controls](controls.md) in the remote session. By default, **Super + M** finds a window and **Super + C** brings it to your viewport. If you share an application between local and remote desktops, [force quitting](controls.md#common-shortcuts) can affect both.

**Press Ctrl + Alt + Esc to return to your local desktop.** The connection stays open and the window is minimized. Selecting the window again restores fullscreen. To disconnect, minimize the window and close it from the taskbar or similar.

In a fullscreen interactive connection, relative mouse or trackpad movement is sent to the remote host. On Windows, while the client is foregrounded, the left and right Windows keys are sent as the corresponding Super keys, and Alt + Tab and Alt + F4 are also sent to the remote host. Some keys remain local when reserved by the OS or WM, or when the environment does not allow input capture. If the local machine is also running Axial, update the compositor as well.

On Windows, run with `--stats` and wait for `keyboard: foreground grab active (DirectInput buffered)`. Hold a Windows key before trying other keys. With the default bindings the remote grid should appear, and releasing the key should leave the local Start menu closed. Check that `Super + Enter` opens Alacritty on the remote desktop or `Home + Enter` opens the configured terminal (Konsole by default). Keys without a remote equivalent are suppressed locally and reported as `unmapped key suppressed locally` with `--stats`. If keyboard capture cannot start, the client exits with an error. Windows handles `Ctrl + Alt + Delete` locally.

The Windows client detects physical key positions whenever it regains focus. It leaves the [remote keyboard settings](settings.md) unchanged. With Japanese layouts on both ends, check that the two keys to the right of P type `@` and `[` in a remote terminal and that the keys below type `:` and `]`. If Fcitx5 uses the half-width/full-width key as its trigger, check that it toggles Japanese input.

## Image Quality and Bandwidth

The defaults target 5 Mbps of video at up to 30 fps on a roughly 6 Mbps connection. This leaves room for network headers and input. The encoder increases compression during motion. If frames are still too large, the update rate drops. If scrolling at 4K feels slow, try `--size 1920x1080`.

Use the following command to select the defaults for this session even if your existing `rd.yaml` still forces maximum quality.

```sh
axial-rd-client alice@192.168.1.10 --bitrate 5M --fps 30 --max-q-index 200 --stats
```

On a fast LAN, use the following settings to prioritize maximum quality.

```sh
axial-rd-client alice@192.168.1.10 --bitrate 100M --fps 60 --max-q-index 1 --stats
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

If input is slow, add `--stats` to an interactive connection. For example, connect with `axial-rd-client alice@192.168.1.10 --stats` and move the pointer for a few seconds. During input, the terminal prints approximately once per second `input number queued=count total=count keyboard=count keyboard_received=count keyboard_down=count`, followed by `acknowledged` with the same number. The latter is round-trip time until the server finishes processing input for the Seat. It does not include application response or screen update time.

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
