# Control API v1

[日本語](../../jp/api/control.md) · [Contents](../index.md)

Run this example inside Axial with `capture: true` to inspect the active local display. Public sockets are unavailable on the [login screen](../integrations/greeter.md).

```python
import os
import socket

with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
    sock.settimeout(5)
    sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "axial-seat0.sock"))
    with sock.makefile("rb") as replies:
        sock.sendall(b"api\n")
        if replies.readline() != b"OK 1\n":
            raise RuntimeError("Axial Control v1 required")
        sock.sendall(b"info\n")
        line = replies.readline()
        if not line.endswith(b"\n") or not line.startswith(b"OK "):
            raise RuntimeError(line or "disconnected")
        print(line.decode().split()[1:])
```

## Connections and replies

Commands before [Experimental](#experimental) are [Stable](overview.md). Sockets live in a private `$XDG_RUNTIME_DIR` owned by the session user.

| Socket | Availability and access |
|---|---|
| `axial-seat0.sock` | With `capture: true`, `info` and `capture` on the active local display. Combining `--headless` and `--agent seat0` also allows input, `list` and named capture |
| `axial-NAME.sock` | Additional seat from `--agent NAME`, initially assigned to the virtual viewport of the same name |
| `axial-pool.sock` | A positive `preallocated_seats` reserves a spare seat on connection. After `claim` it is an unassigned additional seat |
| `axial-views.sock` | With `capture: true`, seatless `list` and capture extensions |

Every endpoint replies `OK 1` to `api`. Stop if the version differs. Each seat accepts one connection at a time. If none is free the connection closes. Disconnecting releases held inputs and returns a borrowed seat. Closing an observer preserves local input state.

- Send one UTF-8 line per request, up to 24,128 bytes including the final LF. Invalid UTF-8 or excess length closes the connection.
- Read a complete reply before sending another request. Most replies are a single line containing `OK` with an optional value or `ERR reason`. Fields are space-separated. Ignore trailing whitespace. After a partial response inspect state before retrying an action.
- There is no socket event subscription. Query again for changes or use the Wayland connection below for continuous capture. During a [physical screen lock](../integrations/sharing.md), affected displays disappear from lists and reject assignment, input and capture.

## Additional seats and viewports

New names use 1–32 ASCII letters, digits, `-` or `_`. For `--agent`, capture reserves `views` and a pool reserves `pool` and names starting with `reserved-`. Send these lines over the same pool connection, checking each reply for success.

```text
claim Writer
create work
attach work
info
detach
destroy work
```

| Request | Result and constraints |
|---|---|
| `claim NAME` | Pool only. Returns the actual seat name such as `reserved-1`. Retry with another name on conflict with an existing seat or claimed label |
| `list` | Space-separated viewport names. Works before assignment |
| `create NAME` | Creates a virtual display at the primary display size and returns its ID. Survives disconnection and leaves input routing unchanged |
| `attach NAME` / `detach` | Assign or unassign the input target. Rejected while keys or buttons are held or a grab is active |
| `destroy NAME` | Removes a virtual viewport with no seat or capture users. Windows remain |
| `capture` / `capture NAME` | Returns the composited image with cursors. A named capture works without assignment and leaves routing unchanged |

On successful `capture` read `BGRA8 WIDTH HEIGHT FRAME_ID\n` followed immediately by `WIDTH × HEIGHT × 4` bytes. Rows run left to right and top to bottom, with 8 bits per BGRA channel. There is no row padding or final newline. A frame ID does not certify presentation on a display.

## State

Use an assigned seat. See [coordinates](overview.md).

| Request | Data following `OK` |
|---|---|
| `info` | `width height pointerX pointerY worldLeft worldBottom zoom focusedWindowID`. Origin at 1×, focus 0 when absent |
| `viewports` | Additional seats only. JSON array with `name`, `physical` flag, image `size`, `origin`, `zoom` and `visible` rectangle |
| `windows` | Additional seats only. Includes the 1× `view` rectangle, `grid` size and `windows` from back to front including minimized windows. `rect` is the animation destination. `min` and `max` are pixel dimensions |

Example JSON from `windows` follows.

```json
{"view":[[0,0],[1280,720]],"grid":[16,16],"windows":[
  {"id":12,"app":"editor","title":"Notes","rect":[[0,0],[640,720]],"minimized":false,"min":[1,1],"max":[2147483647,2147483647]}
]}
```

## Camera and input

Only additional seats can change the camera. Every viewer of that viewport sees the change.

| Request | Arguments and effect |
|---|---|
| `view X Y` / `pan DX DY` | Set the 1× lower left using integer World coordinates or deltas. Check the grid-snapped result with `info` |
| `zoom SCALE` | Centered zoom from 0.05 to 20. Reset with 1 |
| `move X Y` / `motion DX DY` | Absolute pointer position in the image or relative movement. Fractions allowed. Excludes the right and bottom edges. Maximum absolute delta per axis is 2147483647 |
| `key CODE STATE` | evdev 1–767 (A is 30). Pair `down` and `up` |
| `button CODE STATE` | Same states, evdev 272–287 (left 272, right 273) |
| `scroll DX DY` | Integer steps from −1000 to 1000 per axis. Right and down are positive |

## Experimental

Send `wmc move #12` from an assigned additional seat to focus window 12. `wmc COMMAND` runs one line of [WMC](../reference/wmc.md) and returns JSON after `OK`. `destination` is a World rectangle or `null`. `tiles` is an array of `id` and `rect` pairs with `null` IDs for empty areas. Local panel operations are rejected.

To bind input to the captured source, follow these steps.

1. Send `current` (active local display), `open NAME` or `create NAME WIDTHxHEIGHT` to `axial-views.sock`. Creation is temporary and subject to GPU limits. Optional trailing `mcp` or `rd` identifies the creator icon and grants no input.
2. Receive one byte with `recvmsg`. If it is `E`, read the rest of the `ERR` line. Success returns `F` with a Wayland connection FD via `SCM_RIGHTS`, then the line `ID OUTPUT WIDTHxHEIGHT GENERATION NAME`. Use [ext-image-copy-capture-v1](wayland.md) with the target `wl_output` on that FD.
3. On a separate additional seat connection send `target ID GENERATION attach NAME`. Prefix `info`, `viewports`, `windows`, `wmc`, camera and input commands the same way. An ID or generation mismatch rejects the request.
4. To commit text send one JSON string, for example `target ID GENERATION text "日本語"`. Decoded text must be 1–4000 UTF-8 bytes without NUL. An inactive `text-input-v3` field or an active IME composition can prevent delivery.
5. Detach the seat and close the capture connection. A temporary viewport disappears after its last user leaves.

Clients predating `api` should switch `windows` and `wmc` to these JSON schemas. Internal fields such as `revision`, `initial_position` and `kind` are no longer exposed.
