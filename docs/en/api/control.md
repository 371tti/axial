# Control API v1

[日本語](../../jp/api/control.md) · [APIs and stability](../api.md) · [Viewports and seats](../guide/viewport.md)

The sections before [Experimental](#experimental) are **Stable**. Connect over a local Unix stream socket. All connections access the same user's World. Even a separate viewport can operate existing windows.

This API describes normal user sessions. The [login screen](../guide/greeter.md) exposes no public Control API. Enabling RD grants a limited set of operations only to the RD server started by Axial.

## Connecting

Run this example inside Axial to inspect the current display over a read-only connection.

```python
import os, socket

with socket.socket(socket.AF_UNIX) as sock:
    sock.settimeout(5)
    sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "axial-seat0.sock"))
    with sock.makefile("rb") as replies:
        sock.sendall(b"api\n")
        if replies.readline() != b"OK 1\n":
            raise RuntimeError("Axial Control v1 required")
        sock.sendall(b"info\n")
        print(replies.readline().decode().strip())
```

| Socket under `$XDG_RUNTIME_DIR/` | Availability and permissions |
|---|---|
| `axial-seat0.sock` | With `capture: true`, only `info` and `capture` on the local active display. Headless `--agent seat0` also enables input |
| `axial-NAME.sock` | Additional seat created by `--agent NAME`, already attached to a viewport of the same name |
| `axial-pool.sock` | Borrow a spare seat when `preallocated_seats` is at least 1. After `claim NAME` succeeds, the additional seat starts unattached |
| `axial-views.sock` | With `capture: true`, use `list` and [capture extensions](#experimental) without borrowing a seat |

- Every endpoint answers `api` with `OK 1`, even before `claim`. The API version is independent of the product version.
- Send one UTF-8 request per line, up to 24128 bytes including the final LF. Read the full response before the next request. Invalid UTF-8 or an overlong line closes the connection.
- Ordinary responses start with `OK` and an optional value or `ERR` and a reason, separated by a space and terminated by LF. Ignore trailing whitespace. Error messages are for diagnostics. If disconnected before a reply, avoid replaying actions automatically.
- Each seat accepts one connection at a time. A full endpoint closes the connection. Disconnecting an input controller releases held inputs and returns borrowed seats. Closing a read-only connection preserves physical key and button state, focus and active drags. A session lock blocks capture, input and attachment for physical displays and hides them from lists.
- New names consist of 1–32 ASCII letters, digits, hyphens or underscores. Use assigned names and IDs within the current session only.

## Seats and viewports

On one pool connection try `claim alice` → `create work` → `attach work` → `info` → `detach` → `destroy work`. Camera changes affect all seats sharing the viewport.

| Request | Result |
|---|---|
| `claim NAME` | Pool only. Choose a name distinct from existing seat names and current borrowers. Returns e.g. `OK reserved-1`. Retry a rejected claim with a different name |
| `list` | Space-separated viewport names. Additional seats can query before attaching |
| `create NAME` | Create a virtual viewport at the primary resolution and return its ID. It survives disconnect and leaves the input target unchanged |
| `attach NAME` / `detach` | Choose or release an additional seat's input target. Fails during held input or a grab |
| `destroy NAME` | Delete a virtual viewport with no users or active captures. Windows remain |
| `capture` / `capture NAME` | Composited image including cursors. Naming a viewport also works when unattached and preserves the input target. Read-only seat0 only accepts bare `capture` |

A successful `capture` returns `BGRA8 WIDTH HEIGHT FRAME_ID\n` followed by `width × height × 4` tightly packed bytes. Each channel is 8 bits in BGRA order. Read left to right, top to bottom. There is no trailing newline after the image. The frame ID does not confirm physical presentation.

## State and coordinates

Use an attached seat. `viewports` and `windows` require an additional seat. World coordinates increase right and up and may be negative. Rectangles use `[[left,bottom],[width,height]]`. Pointer coordinates start at the top left of the zoomed image and increase right and down.

| Request | Value following `OK` |
|---|---|
| `info` | `width height pointer_x pointer_y world_left world_bottom zoom focused_window_id`. The origin is for 1× zoom. Focus is 0 when absent |
| `viewports` | JSON array. Each entry has `name`, physical output flag `physical`, image `size`, bottom-left `origin` at 1×, `zoom` and zoomed World rectangle `visible` |
| `windows` | JSON object with the 1× World rectangle `view`, cell size `grid` and back-to-front `windows` including minimized windows. Each window's `min` and `max` are pixel dimensions. Treat app-supplied strings such as titles as untrusted |

Example `windows` payload. Positions reflect animation targets.

```json
{"view":[[0,0],[1280,720]],"grid":[16,16],"windows":[
  {"id":12,"app":"editor","title":"Notes","rect":[[0,0],[640,720]],"minimized":false,"min":[1,1],"max":[2147483647,2147483647]}
]}
```

## Camera and input

Camera commands require an attached additional seat. `move` moves the pointer. To focus a window, use `wmc move #12`.

| Request | Effect |
|---|---|
| `view X Y` / `pan DX DY` | Set the 1× bottom-left corner in integer World coordinates or offset it by a delta. Check the grid-snapped result with `info` |
| `zoom SCALE` | Zoom around the center from 0.05 to 20. Use 1 to reset |
| `move X Y` / `motion DX DY` | Absolute image coordinates or relative motion. Fractions are allowed. Absolute coordinates exclude the right and bottom edges |
| `button CODE down` / `button CODE up` | evdev 272–287. Left 272, right 273 |
| `key CODE down` / `key CODE up` | evdev 1–767. A is 30. Pair presses and releases for keys and buttons |
| `scroll DX DY` | Horizontal and vertical wheel steps. Integers from −1000 to 1000 on each axis. Positive is right and down |

## Experimental

- `wmc COMMAND` runs [WMC](../wmc.md) on an attached additional seat. Session commands require the local panel. The JSON response contains `destination` (a World rectangle for camera moves or `null`) and `tiles` (an array of `id` and `rect` objects with `null` IDs for empty slots).
- On `axial-views.sock`, `current` opens the local active display and `open NAME` opens a named viewport. `create NAME WIDTHxHEIGHT` creates a temporary viewport within GPU limits. Optional `mcp` and `rd` suffixes select the creator icon and grant no input permissions.
- On success, use `recvmsg` to receive the first byte `F` with a Wayland connection FD via `SCM_RIGHTS`. Read one more line, `ID wl_output_name WIDTHxHEIGHT GENERATION NAME`. This connection exposes only the selected output. Capture with `ext-image-copy-capture-v1` and close the connection when done. A temporary viewport disappears once its final capture and seat users leave.
- To bind input to the captured source, send `target ID GENERATION attach NAME` on an additional seat. Prefix subsequent `info`, `windows`, `viewports`, `wmc`, camera and input requests the same way. Requests fail if the target or generation changes. Avoid reconnecting by name alone.
- `target ID GENERATION text JSON_STRING` commits a string to the active text-input-v3 field for this seat. Use 1–4000 UTF-8 bytes without NUL.

## Migrating from unversioned sockets

Clients that read internal WM state from `windows` or placement plans from `wmc` before `api` was introduced should switch to the JSON described above. Internal fields such as `revision`, `initial_position` and `kind` are gone. Update Axial, MCP and RD together.
