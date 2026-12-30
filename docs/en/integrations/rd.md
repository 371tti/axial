# Remote desktop setup and connections

[Contents](../index.md)

Control the same [World](../concepts/world.md) from another device. A new display has a separate camera and input. On a shared display, others see camera changes too. Independent displays stay connected during a [physical screen lock](sharing.md).

| Device | Required AV1 support |
|---|---|
| Axial host | Vulkan Video encoding |
| Linux / Windows client | Vulkan Video decoding on Linux, D3D11 Video decoding on Windows |
| Android 10 or newer (arm64-v8a / x86_64) | MediaCodec decoding at the chosen resolution |

The [installer](../getting-started/install.md) includes server and client. Match [standalone releases](https://github.com/371tti/axial/releases/latest) to the host. Configure [pre-login access](greeter.md) separately.

## Enable the host

1. Run `axial-rd-server passwd alice` to set an RD name and password. Registering again replaces the single account. The server stores credentials and its key in the private directory `~/.config/axial/rd/`.
2. Enable the server under **Remote access** and set the listening IP, or add the following to `~/.config/axial/config.yaml`. Log in again if you enabled `capture`.

```yaml
capture: true
rd_server: 192.168.1.10
```

Substitute the host address. `127.0.0.1` accepts local access and `0.0.0.0` listens on every IPv4 interface. The default `rd_server: null` disables automatic startup. To start manually, run `axial-rd-server 192.168.1.10` inside Axial. Omitting the address selects `127.0.0.1`. An automatically launched server stops with Axial.

## Connect from a PC

On first contact compare the public key SHA-256 on both ends, type `yes` and enter the RD password. If the key changes, stop and verify the change independently before running `--forget` for the same destination and checking again.

```sh
axial-rd-client alice@192.168.1.10 --list
axial-rd-client alice@192.168.1.10 --viewport DP-5-Viewport --view-only
axial-rd-client alice@192.168.1.10 --size 1920x1080
```

Use `.\axial-rd-client.exe` in Windows PowerShell. For standalone Linux run `chmod +x axial-rd-client-linux-x86_64` once, then use `./axial-rd-client-linux-x86_64`.

- Check names with `--list`. `--viewport` keeps the existing display's resolution. `--view-only` sends no input and consumes no spare seat. Interactive access needs one free seat.
- Omit the display name to create a temporary display. It defaults to the client's primary display size with odd dimensions rounded down by 1 px. If it exceeds [AV1 limits](../api/rd.md), set even dimensions with `--size`.
- **Ctrl + Alt + Esc** minimizes without disconnecting. Select the window again for fullscreen or close it to disconnect. In the foreground, Windows sends Win, Alt + Tab and Alt + F4 to the host. Ctrl + Alt + Delete stays local.

## Quality and bandwidth

The server reads [`~/.config/axial/rd.yaml`](../../../rd.yaml) at startup. Defaults are UDP 4433, a 5 Mbps video target ceiling, 30 fps and maximum Q-index 200. Specify `--port` on the client for a different port. Override video settings per connection.

```sh
axial-rd-client alice@192.168.1.10 --bitrate 100M --fps 60 --max-q-index 1 --stats
```

This example favors quality on a fast LAN. `--bitrate` accepts 500K–500M bps, `--fps` 1–240 and `--max-q-index` 1–220. A value of 1 fixes quality at its highest. Larger values allow stronger compression under pressure. Even at maximum quality, 8-bit 4:2:0 can blur colored text. The target drops as the send queue grows and recovers when it drains. Reduce resolution for smoother motion.

## Android

1. Open **Axial RD → Add PC** and enter the host and RD username. For a new desktop, use the 1280×720 default or choose a portrait or landscape resolution matching your screen. For an existing desktop, leave the name blank to choose after sign-in. Advanced settings include UDP port, bitrate and FPS.
2. Choose **Save and connect** or tap a saved card. Verify the key on first use and enter the password. The app does not store passwords. After verifying a key rotation, use **Forget server key** in the card’s ⋮ menu. If the connection fails, choose **Edit PC** to correct its settings.
3. Drag the dotted **toolbar** handle to move the controls together. Tap it to collapse the toolbar to one movable button. Tap again to expand. Use ⋮ to switch between vertical and horizontal layouts or reset the toolbar. The app remembers the layout separately for portrait and landscape.
4. In **touchpad** mode, slide one finger to move the pointer, tap to click or hold and drag. Tap with two fingers to right-click or slide to scroll. Pinch to zoom locally and pan with two fingers while zoomed in. Choose ⋮ → **Fit to screen** to see the entire desktop.
5. Check **Viewport** to drag and pinch the shared camera. Choose ⋮ → **Reset position and zoom** to return to the origin at 1×. In **Window**, drag with one finger to move or change the distance between two fingers to resize from a fixed top left. Clear the selection or press Android Back to resume touchpad control.
6. The **keyboard** button opens the Android keyboard with an extra row. Ctrl and Alt stay in place. Swipe the row for arrows and navigation keys, or tap Fn for F1–F12. Text composed on the device needs a `text-input-v3` field. Closing the keyboard restores the previous control mode.
7. Rotation keeps the session connected. Choose ⋮ → **Disconnect** and confirm to end it. Hiding the app also disconnects.

## Diagnose video and input

`--probe --size 1920x1080` checks control round-trip time and first-frame decoding and color conversion without opening a window. If successful replace `--probe` with `--stats` and scroll for several seconds.

- `UDP` measures all received payload, `AV1` measures assembled video and `incomplete` counts partial frames displaced by newer ones. Zero video is normal when idle. `Qavg` is mean Q-index and `RTT` is round-trip time. Enable `stats: true` in the host's `rd.yaml` for `target`, `lost`, `dropped` and `queue`.
- Input `acknowledged` measures the round trip through seat processing. To diagnose the Windows half-width/full-width key, move the pointer for a baseline, press and release once and move again after one second. For `kanji` reported as `button`, expect `keyboard_received` +1 or +2. For `toggle` expect +1. Both should show `keyboard_down` +1 and `keyboard` +2. Repeat on the same connection and check the [IME](desktop.md) if sent counts match.
