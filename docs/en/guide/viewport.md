# Viewports and seats

[日本語](../../jp/guide/viewport.md) · [User guide](../guide.md) · [Architecture](../architecture.md)

A viewport shows part of the workspace. A seat groups input devices such as a keyboard and pointer. Several seats can control the same viewport, and you can reserve a seat without attaching it to one.

For GUI applications that discover seats only at startup, `preallocated_seats: 2` advertises two spare seats. The default is one. Reserving seats neither creates more shared screens nor limits the number of viewports.

## Assign a seat

Connect to `$XDG_RUNTIME_DIR/axial-pool.sock` and send `claim alice` followed by a newline. A response such as `OK reserved-1` gives you an unattached seat. Send `create work` and `attach work` on the same connection. Another seat can also `attach work`. The name lasts for the connection. A full pool closes the connection. Disconnecting returns the seat. When the pool is enabled, `pool` and names starting with `reserved-` are reserved for internal use and cannot be used with `--agent`.

## Capture a viewport

The default `capture: true` opens `$XDG_RUNTIME_DIR/axial-views.sock` for processes of the same user. Set `capture: false` to disable it. `--capture` and `--no-capture` override this at startup. Terminate each command with a newline.

- `list` returns `OK` followed by viewport names.
- `create work 1920x1080` creates a temporary viewport. `open work` shares an existing camera and resolution. Both send a Wayland connection using `SCM_RIGHTS` with the first byte `F`, followed by a line containing `ID wl_output_name WIDTHxHEIGHT`. Errors begin with `ERR`.
- Only the selected output is visible on this connection. Capture it with `ext-image-copy-capture-v1` and close the connection when done. For input, claim a seat separately and `attach work`. A temporary viewport disappears once its last viewer, recorder and seat have left. Its windows remain.

## Viewport control GUI

Install GTK 4.8 or later and PyGObject. Start Axial with `preallocated_seats: 2`. Run these in separate terminals inside Axial.

```bash
python3 tools/viewport.py --claim alice
python3 tools/viewport.py --claim bob
```

1. Enter `work` and click **Create**. **List** shows existing names. **Select** previews a viewport without routing input to it.
2. Click **Attach** to direct input there. Click the preview to use the keyboard. **Set camera** sets the bottom-left corner in world coordinates.
3. Attach the other seat to `work` to try shared control. **Detach** each seat before using **Destroy** to remove the viewport.

For a fixed seat, start Axial with `--agent alice` and run `python3 tools/viewport.py --socket axial-alice.sock`. The preview requests a fresh image roughly every 150 ms.

## Computer use

Try this without switching TTYs. You need Vulkan and a private `XDG_RUNTIME_DIR` owned by your user.

```bash
target/debug/axial --config ./config.yaml --headless 1280x720 --duration 120 --agent alice --agent bob -- \
  zenity --text-info --filename=docs/en/guide.md --width=800 --height=500
```

Use the [Python API](../../../tools/axial_agent.py) from the repository root in another terminal with the same `XDG_RUNTIME_DIR`. It requires only the Python 3.10+ standard library. This example saves an image from a fixed Seat, then borrows a spare Seat to click the center of the same viewport, press Down and scroll.

```python
from pathlib import Path
from tools.axial_agent import Seat

with Seat("alice") as seat:
    print(seat.info(), seat.windows())
    Path("frame.png").write_bytes(seat.capture().png())

with Seat.claim("robot") as seat:
    print(seat.viewports())
    seat.attach("alice")
    seat.click(640, 360)
    seat.press(108)  # Down
    seat.scroll(0, 1)
```

Use `capture("bob")` to capture another viewport without redirecting input. Read raw pixels via `.bgra`. A chord such as `press(29, 30)` sends Ctrl+A and releases the keys in reverse order. To drag, call `seat.motion(dx, dy)` inside `with seat.hold(272, button=True):`. Closing the connection returns a borrowed Seat.

Pass requests from the table below as separate arguments, e.g. `seat.request("create", "work")`. A rejected request raises `CommandError` and leaves the connection usable.

### Socket protocol

- `preallocated_seats: 0` disables the pool socket. The default `seat0` socket grants read-only access to the primary viewport. `--agent NAME` creates an additional seat and attaches it to a new viewport of the same name. In headless mode only, `--agent seat0` enables input and capture on the primary viewport.
- Seats share windows and application state. Enable these sockets only in a trusted environment because other processes running as your user can connect. For [applications using one Seat for input](workarounds.md#electron-seat), click the window from the Seat you want to use.
- Connect via a Unix stream socket at `$XDG_RUNTIME_DIR/axial-NAME.sock`. The primary name is `seat0`. Other names consist of 1–32 alphanumeric characters, underscores or hyphens. Each seat accepts one connection at a time. Disconnecting releases held keys and buttons.
- Send one request per line, up to 256 bytes including the newline. Replies are one line beginning with `OK` and values or `ERR` and a reason. A successful `capture` instead returns `BGRA8 WIDTH HEIGHT FRAME_ID` and then `width × height × 4` tightly packed bytes starting at the top left. This does not confirm presentation on a physical display.

| Request | Effect |
|---|---|
| `list` | List viewport names separated by spaces |
| `create NAME` | Create a viewport for external capture at the primary resolution without changing the attachment |
| `destroy NAME` | Remove an external viewport with no attached seats and stop its streams |
| `attach NAME` | Route an additional seat to a viewport, e.g. `DP-5-Viewport` |
| `detach` | Remove the input assignment while keeping the seat and viewport |
| `info` | Return width, height, pointer X/Y, bottom-left world X/Y, temporary zoom and focused window ID (0 if none) |
| `windows` | Return space-separated `ID,X,Y,width,height` entries in screen coordinates, including offscreen windows |
| `capture` / `capture NAME` | Capture the composition including cursors. Additional seats can name a viewport even when unattached, without changing the input target. Read-only sockets can capture only the primary viewport. |
| `view X Y` | Set the bottom-left corner in integer world coordinates. The central grid aligns to the nearest intersection. |
| `move X Y` | Move to absolute screen coordinates |
| `motion DX DY` | Send relative motion. Right and down are positive. Fractional values are allowed. |
| `button 272 down` / `button 272 up` | Send an evdev mouse button (272 left, 273 right) |
| `key 30 down` / `key 30 up` | Send an evdev key (30 is A) |
| `scroll DX DY` | Send horizontal and vertical wheel steps. Right and down are positive. |
