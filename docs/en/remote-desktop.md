# Remote Desktop

[日本語](../jp/remote-desktop.md)

[Architecture](architecture.md) · [Viewport capture](outputs.md#internal-viewport-capture-interface) · [Seat input](wayland.md#input) · [Screen lock](wayland.md#screen-lock) · [RD performance study](rd-performance.md)

RD is being rebuilt from scratch, including its server, client, and communication protocol. It does not preserve compatibility with the previous RD architecture, connection procedure, or wire format. The full rewrite is limited to RD-specific processing. Axial's common Viewport capture, Seat input, and Shell mechanisms are used.

See the [guide](guide/remote-desktop.md) for startup and connection instructions.

## Responsibilities and Connections

`axial-rd-server` runs as a separate process from Axial and handles network connections and video encoding. The Axial compositor does not listen for network connections. Clients can specify a resolution. Remote Viewports use normal compositing and Shell behavior. The Shell uses a dynamically added `wl_output`.

Even while the [screen is locked](wayland.md#screen-lock), an authenticated client can create an independent Viewport and operate existing Windows in the same World. Exclude Viewports associated with physical displays from `--list` and end existing streams.

`capture` in `config.yaml` controls the same-user screen-capture socket and defaults to enabled. `rd_server` defaults to `null`. Only when a listening IP is explicitly provided does Axial start the server from the same directory after preparing the capture socket. Automatic startup requires `capture: true`. Live changes to `rd_server` affect only the managed child process. Stopping it disconnects existing clients. Once the child exits, Axial starts the server on the latest listen IP or leaves it stopped for `null`. Exiting the server does not end the session. When Axial exits, it also stops any server it started automatically.

## RD Server Authentication

On first startup, the server generates and saves a private key and self-signed certificate, then displays the public-key SHA-256 fingerprint. It uses the same key after restart.

The client verifies the destination before sending a username or password.

- On first connection, display the hostname or IP address, port, and public-key fingerprint. Save the destination's public key and proceed to login only after the user explicitly approves it by comparing it with the value displayed by the server.
- On later connections, compare against the saved public key automatically. If the key differs, reject the connection without replacing the saved key. To change keys, the user must explicitly delete the old entry and verify the new key using the first-connection procedure.

## RD Account Management

Manage exactly one RD-specific account, independent of Linux users. Registration and changes are performed on the server. Do not add a database or persistent authentication service.

| Operation | Example command |
|---|---|
| Initial registration or password change | `axial-rd-server passwd username` |
| Start server | `axial-rd-server 0.0.0.0` |
| Connect client | `axial-rd-client username@192.168.1.10` |

During registration or change, prompt twice for the new password without displaying it. Save settings to `~/.config/axial/rd.yaml`. Keep credentials and keys in `rd/` under the same directory.

- `rd/account` stores the username and an Argon2id hash using a new random salt for each registration or change.
- Store the private key in `rd/server.key` and the self-signed certificate in `rd/server.crt`. Restrict access to credentials and private keys to their owner.
- The client does not store the password. Rate-limit authentication retries after failure.

## RD Login

Authenticate access to the running Axial Session with a username and password. Do not require per-connection codes or host-side approval. Encrypt all traffic, including authentication.

- Multiple devices may connect simultaneously with the same account. All connections share the same World as local clients, and new Viewports can access existing Windows.
- Before authentication, do not expose the Viewport list or video, create Viewports, or accept input.

## RD Viewport Selection and Disconnection

- By default, create a temporary Viewport at the specified resolution with an independent camera looking into the same World. Use the physical pixel size of the client’s primary monitor for a new Viewport and open fullscreen on that monitor. If no primary is defined, use the first monitor. Round odd dimensions down by one pixel for NV12. Explicit `--size` takes precedence. Headless `--probe` defaults to 1920×1080.
- Share an existing camera and resolution only when the user explicitly selects an existing Viewport after authentication. Do not reset its camera or change its resolution on connect. Panning remotely while sharing with a physical display pans the physical display to the same region.
- Pass the selected Viewport ID, whether new or existing, to the common capture path. If the target disappears, notify the client and do not automatically connect it to another Viewport.
- View-only connections do not consume a Seat. Lend one spare Seat only to an interactive connection and assign it to the selected Viewport. Seats are independent per connection even when multiple connections share a Viewport.
- Text composition follows the host’s [per-Seat IME isolation rules](wayland.md#ime-seat). View-only connections receive no IME.
- On disconnect, end capture for that connection, release its Seat's pressed inputs, and return the Seat. Automatically delete only temporary Viewports created by RD. If other connections or recordings still use one after its creator disconnects, retain it until the last use ends. Keep Windows in the World.
- The initial implementation does not save per-device camera positions for reconnection. Selecting a surviving Viewport again shows its current visible region.

## Session Processing

The desktop client starts fullscreen. While an interactive connection is in the foreground, forward every key that the OS can deliver to the application and suppress local shortcuts. Forward the left and right Windows keys as the corresponding Super keys. On Windows, acquire the keyboard with DirectInput using `DISCL_FOREGROUND | DISCL_EXCLUSIVE | DISCL_NOWINKEY`. A worker waits for notifications. The UI thread that acquired the device reads buffered presses and releases in order. In a foreground fullscreen interactive session, suppress local shortcuts even for keys with no evdev equivalent. OS-reserved sequences such as `Ctrl + Alt + Delete` are outside this policy. Reserve `Ctrl + Alt + Esc` for local escape. It minimizes the client while keeping the connection alive. On escape or focus loss, release all forwarded buttons and keys and release input capture. On refocus, resume fullscreen. In interactive mode, confine the pointer to the display area. View-only mode sends no input and does not capture keys.

Each time the Windows client acquires the keyboard, it queries DirectInput's `DIPROP_SCANCODE` for each physical key and sends the corresponding evdev code. When DirectInput identifies the half-width/full-width key (`DIK_KANJI`), send the position left of 1 even when no scan code is available. For a DirectInput toggle button, translate each change to either state into one press and release. Forward ordinary button presses and releases separately to preserve holds and modifiers. Buffer offsets vary by keyboard and must not be treated as scan codes. The remote Seat's XKB layout and the application's input method determine characters and IME actions.

Send relative movement deltas for mouse and trackpad. Preserve fractional deltas independently of the client's display resolution. The remote Seat owns the cursor position and normally moves it within the visible area. During Mod operations, hold the cursor position fixed and pass movement deltas through to WM unchanged, including at screen edges.

- **Input and control** share an event loop. Handle connection management and setting changes. Pass input in receive order to the permitted [Seat input path](wayland.md#input). Do not wait for video capture, GPU work, or video transmission to finish.
- **Video** independently captures the [composited Viewport result](outputs.md#internal-viewport-capture-interface), encodes it, and sends it. Do not repeat capture and encoding of unchanged content while idle.
- Use a fixed number of video buffers. If processing falls behind, discard older unprocessed frames before encoding and retain the latest update. Do not reuse a buffer until its use has completed. Do not apply this discard policy to input events.

## RD Session Image Quality Settings

At connection time, specify `--bitrate` (500,000–500,000,000 bps), `--fps` (1–240), and `--max-q-index` (1–220) independently. The server fills in omitted values from `rd.yaml`, validates ranges before reserving a Viewport and Seat, and returns the accepted values. Settings do not affect other connections. Defaults are a 5 Mbps target, a 30 fps limit, and a maximum Q-index of 200. A limit of 1 locks quality at the highest setting.

Choose the keyframe quantizer from pixel count, bitrate, and the preceding quantizer. Budget one frame interval for predictions and at least one sixth of a second for keyframes. If a frame exceeds three times its budget and more compression is allowed, encode it once more using the converted NV12 data. Adjust the next quantizer based on the final encoded size.

## RD Video Pipeline

Linux uses Vulkan Video through `ash`. Windows uses D3D11 Video (DXVA). Select the path for the build target OS. RD video processing does not depend on FFmpeg, `vidr`, `wgpu`, or `dav1d`.

| Component | Video path | Required startup capability |
|---|---|---|
| Server | Composited Viewport → DMA-BUF → Compute Shader conversion to NV12 → AV1 encoding → QUIC | Vulkan Video AV1 hardware encoding |
| Linux client | QUIC → AV1 decoding → Shader color conversion for display → display | Vulkan Video AV1 hardware decoding |
| Windows client | QUIC → AV1 decoding → Video Processor conversion from NV12 to BGRA → DXGI display | D3D11 Video AV1 Profile 0 hardware decoding and color conversion |
| Android client | QUIC → restore AV1 sequence header → MediaCodec → TextureView | AV1 decoder at the negotiated resolution |

On [Android](guide/remote-desktop.md#android), Rust owns QUIC, reassembly and the control stream. JNI delivers the peer fingerprint and compressed frames to Kotlin. The app handles per-endpoint key checks, Material 3 screens and translation of gestures into relative motion and evdev events. Rust adds a temporal delimiter to every frame and a matching AV1 sequence header to keyframes. The app selects a MediaCodec decoder after learning the resolution. It keeps only the newest pending compressed frame and sends `KeyReady` when the decoded output timestamp matches the keyframe ID.

Android converts screen coordinates to decoded video pixels, accounting for letterboxing. The server uses the existing [Control API](api/control.md) on the connection’s assigned Seat. View-only connections have no Seat.

- `BeginViewport` records the anchor and starting scale. The server uses the total displacement and scale in `Transform` to apply `pan` and `zoom` around the fingers’ midpoint. It rounds cumulative movement to the World grid and sends only the difference from the previous position. Changing the number of fingers resets the baseline. `Home` restores the origin at 1×.
- `BeginWindow` uses `info` and `windows` to select the topmost non-minimized window under the first finger. Its ID stays fixed until `EndGesture`. The server builds `wmc place` from `Transform` and `wmc resize` from the changes in finger spacing in `ResizeWindow`. Clients cannot submit arbitrary WMC strings. Touching empty space selects nothing. A WMC rejection sends `GestureRejected` and suppresses the remainder of that gesture.

The Android IME keeps unfinished composition on the device. ASCII commits up to 48 characters that map to US keys use evdev events. Other commits use `Text` (1–4000 UTF-8 bytes without NUL). If the remote field rejects the text, the server sends `TextRejected` and continues streaming video and input. A broken control socket or malformed response ends the connection.

On Linux and Windows, uncompressed frame transfer and conversion stay on the GPU. The CPU handles control, communication, and transfer of compressed data. Do not use the generic capture SHM path for RD.

On Linux and Windows each endpoint checks at startup for the capabilities required by its role. If unsupported, report the missing capability and abort startup of that RD process. Do not fall back to software. AV1 support is not required to start the Axial compositor.

Use AV1 Main, 8-bit, 4:2:0, BT.709 limited range. Set STREAMING, DESKTOP, and HIGH_QUALITY for Vulkan. Specify the largest [qualityLevel](https://docs.vulkan.org/refpages/latest/refpages/source/VkVideoEncodeQualityLevelInfoKHR.html) exposed by the GPU when creating session parameters and during the first encoding control operation. Determine the interval until the next capture from the FPS limit and preceding encoded size. Preserve the interval implied by the configured bitrate and ensure transient congestion does not delay the next recovery check by more than 250 ms. Continue processing input and retransmission requests while waiting. Accept compressed frames up to 15 MiB. Require even dimensions and a size that both endpoints can fit in a supported single tile.

RD uses ALPN `axial-rd/7`. Both peers use an [AV1 sequence](https://aomediacodec.github.io/av1-spec/av1-spec.pdf) with per-frame selection of screen content tools and integer motion vectors. The encoder requests palette permission and integer motion. Keyframes also permit intra block copy (IntraBC).

Since [drivers may override requests](https://docs.vulkan.org/spec/latest/chapters/videocoding.html), Vulkan and D3D11 derive decoder settings from the frame header. Integer motion omits the high-precision motion bit. IntraBC omits loop filter parameters.

Send a keyframe first and then every 120 frames. Use AV1 single-reference prediction. Difference frames reference only the latest keyframe. Keep reference slot 0 until the next keyframe, and do not use the decoded difference frame in slot 1 as a reference. Intermediate difference frames may be dropped during transport or while waiting to display.

On Linux, require support for sharing the DPB and decode destination. If decode and rendering queues belong to different families, share images with Concurrent Sharing. The rendering queue waits for decode completion and uses a Slang Shader to read the NV12 Y and UV planes as R8 and RG8, converting to BGRA. Directly sample the decode destination if its format supports both sampling and mutable formats. If direct sampling is unavailable but image transfer is supported, copy both planes on the GPU to an ordinary NV12 image and pass that to the same Shader.

On Windows, perform decoding and color conversion in order on the same D3D11 immediate context. Convert the unpadded video region from BT.709 limited range to full-range RGB and write it to the swapchain back buffer.

On both operating systems, `--probe` uses the same decode and color-conversion path as a normal connection. Only for diagnostics, sample pixels before and after conversion and report each channel's value range.

The server holds one capture DMA-BUF. Request the next capture only after GPU read completion. Input and control do not wait for this completion. The client holds one latest completed compressed frame and separates presentation from its input event loop.

## RD Communication

Use one [QUIC](https://www.rfc-editor.org/rfc/rfc9001.html) connection per session. Send login, input, and control over a bidirectional stream that guarantees ordering and retransmission. Send AV1 video using [QUIC DATAGRAM](https://www.rfc-editor.org/rfc/rfc9221.html).

Pace large frames in batches of about 5 ms of the configured bitrate, with a minimum of one packet per batch. Reset the refresh timer on each incoming fragment. Record available send capacity per connection and treat any decrease as queued data. In addition to QUIC's loss control, skip a frame if queued data exceeds 50 ms at the current target bitrate, or the entire frame cannot fit. Adjust the target every 250 ms: reduce it by 25% during congestion. When the queue clears, increase it by 10% of the requested value until it reaches that value. The receiver must not pass incomplete frames to the decoder. Make input latency, communication CPU use, and video send-queue time measurable.

If the path MTU shrinks during a frame and QUIC rejects an oversized fragment, abandon that transmission and keep the connection open. Use the smaller fragment size only with a new frame ID.

After sending a keyframe, wait for the client to decode it and return its number as `KeyReady` on the control stream before requesting the next video capture. Continue input processing while waiting. If acknowledgment is delayed beyond the longer of 100 ms and four times the RTT, retransmit the same number once, only if it fits using the same fragment size. If updates stop, the client reports the last frame number it received. If the server has newer content, send its latest retained image with a new number. Do not retransmit individual missing fragments or re-encode while the screen is static.

### Input Acknowledgment

With `--stats`, the client sends a Ping on the same control stream immediately after input, approximately once per second while input is active. The server responds with Pong only after processing preceding input for the Seat. This measures round-trip time including client-side send queueing, transport, and Seat processing. Do not record key contents or pointer coordinates. This measurement excludes waiting for the screen to display the result.
