# RD connections and wire format

[日本語](../../jp/api/rd.md) · [Contents](../index.md)

**Internal**. Match the dedicated client and server revisions. This page describes ALPN `axial-rd/7`. Compatibility with third-party clients and fallback to older versions are not guaranteed. See [connection and quality settings](../integrations/rd.md) for usage.

## Connection and authentication

QUIC runs over UDP (default 4433) with TLS name `axial.invalid`. On first contact verify the SHA-256 of the server public key (SPKI). Subsequent logins require a match against the key saved for that host and port.

The client opens one bidirectional control stream. Each message consists of a big-endian `u16` byte length followed by that many postcard bytes. Trailing data is rejected. Order in the [type definitions](../../../crates/axial-rd/src/protocol.rs) is part of the wire format.

1. Open the stream within 90 seconds of connecting. Within 10 seconds of acceptance send `Login { user, password }`. The name takes 1–32 ASCII letters, digits, `-` or `_`. The password takes 1–1024 bytes. The server verifies it using Argon2id.
2. Receive available names in `Views`. Within 60 seconds send `Option<Open>`. `None` ends a listing. `Some` specifies `target` (`Create { width, height }` or `Share(name)`), `view_only` and optional `bitrate`, `fps` and `max_q_index`.
3. `Opened` returns the selected `name`, `width`, `height` and three video settings. Normal input requires one spare seat. Viewing alone uses none. The [login screen](../integrations/greeter.md) accepts only one connection to an existing display.

For example `axial-rd-client alice@192.168.1.10 --viewport DP-5-Viewport --view-only` sends `Share("DP-5-Viewport")` and `view_only=true` with server video defaults.

## Video

New AV1 displays require positive even dimensions, width at most 4096 and `ceil(width/64) × ceil(height/64) ≤ 2304`. Existing displays also require even dimensions for NV12. Both GPUs must support the chosen size.

[Video datagrams](../../../crates/axial-rd/src/protocol/video.rs) carry a 16-byte header and an AV1 fragment. The header stores frame ID (u64), total length (u32, at most 15 MiB), nominal chunk length (u16) and zero-based fragment index (u16), in order and big-endian. The receiver retains only the latest incomplete frame.

Predicted frames reference only keyframes. Return `KeyReady(id)` after decoding a keyframe. The server waits for this acknowledgement before advancing. `Refresh(last)` requests a repeat when a newer frame is available.

## Input and termination

- `Motion` carries relative movement, `Key` and `Button` carry evdev codes and pressed state, `Wheel` uses integer steps and `Text` commits a string. [Control](control.md) limits apply. `Pong(token)` in response to `Ping(token)` confirms processing of preceding input. Verify application repaint separately.
- `BeginViewport` / `BeginWindow` starts at a video point measured from the top left. Send total displacement and scale since the start in `Transform` (scale 1 for windows), or total displacement in `ResizeWindow`. Finish with `EndGesture`. `Home` resets the camera to the origin at 1×.
- `TextRejected` and `GestureRejected` leave the session open. Authentication, selection or video failures may return `Error` or disconnect. Input on a read-only connection or invalid sequencing can terminate the session. `Close` or disconnection releases held input, seat and capture. Temporary displays disappear after the last user leaves.
