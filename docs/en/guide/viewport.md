# Viewports and seats

[日本語](../../jp/guide/viewport.md) · [User guide](../guide.md)

[Use MCP](#axial-mcp) · [Control GUI](#viewport-control-gui) · [Assign a seat](#assign-a-seat) · [Capture](#capture-a-viewport) · [Control socket](../api/control.md)

A **viewport** is a camera onto part of the desktop. A **seat** groups input devices such as a keyboard and pointer. Several seats can operate one viewport. You can also reserve a seat before choosing a viewport.

![Holding Mod reveals the Design and Editor viewports and the cursors for Iris and Atlas](../../assets/screenshots/mcp-cursors.png)

Hold **Mod** to reveal the other viewports. In this example **Iris** operates **Design** on the left, while **Atlas** operates **Editor** on the right. The tab names the viewport and the cursor tag names the seat. Your standard pointer is the black arrow with a white outline. It also shows a name when several seats operate your viewport.

The robot marks a viewport created by MCP. A monitor marks a physical display, a monitor with an arrow marks RD, and overlapping squares mark other virtual displays. Sharing an existing viewport keeps its icon.

[Assign physical keyboards and pointers](settings.md#physical-input-seats) to use independent pointers on the same display. Physical seats configured at startup are separate from the reserve. Seats added later share the reserve with RD and MCP.

Axial advertises 16 spare seats by default for applications that discover seats only at startup. Changes to the [spare seat count](settings.md#spare-seat-count) take effect on restart. Reserving seats neither creates viewports nor limits their number.

## axial-mcp

A temporary viewport looks onto the same desktop. **With `--input`, an agent can also operate existing windows.** Choose a read-only share if the agent only needs to see your screen.

In this [12-second demo of two MCP connections](../../assets/axial-mcp.mp4), Iris changes the animation duration in Settings and Atlas reads back the value from `config.yaml` in a terminal. Each connection uses its own seat and viewport.

| Goal | Arguments to `axial-mcp` | First call |
|---|---|---|
| Show your current display | `--share-current` | `observe` pins the first shared display |
| Show a display by name | `--viewport DP-5-Viewport` | `observe` |
| Give an agent a camera and input | `--create 1280x720 --input` | `start` names the viewport and seat |

Keep `capture: true` and `mcp: true` (both defaults). Turning off MCP under [Remote access](settings.md#remote-access) releases the views and seats used by MCP. After re-enabling it, call `start` again for a work session. Restart `axial-mcp` to authorize an existing display again after sharing it.

### Register with a host

Both installers provide `/usr/bin/axial-mcp`. If you opt in, the installer adds the arguments below to the shared ChatGPT Desktop and Codex settings. Automatic registration requires an interactive terminal, `jq` and the Codex CLI (standalone or bundled with ChatGPT).

For manual registration, add the following configuration to an MCP host running as the same user as Axial. The host starts a process on demand and communicates over stdio.

```json
{
  "mcpServers": {
    "axial": {
      "command": "/usr/bin/axial-mcp",
      "args": ["--create", "1280x720", "--input"]
    }
  }
}
```

After registration, log in to Axial and restart the MCP server in the host. If you see `missing XDG_RUNTIME_DIR`, run `printenv XDG_RUNTIME_DIR` in an Axial terminal and set the server environment variable to that value. Rerunning the installer updates the path for unmodified installer-managed entries.

### MCP server options

Set the default pointer duration and idle timeout in [Remote access](settings.md#remote-access). To override them for one host, edit `args` in its registration and restart that host's `axial-mcp` process. Axial can keep running. For 200 ms pointer moves and a 10-minute idle timeout, replace the `args` array above with this one.

```json
["--create", "1280x720", "--input", "--cursor-duration", "200", "--idle-timeout", "600"]
```

| Argument | Effect | If omitted |
|---|---|---|
| `--create WIDTHxHEIGHT` | Set the initial work viewport size. We recommend `1280x720`. The long side can be up to 3840 px and the short side up to 2160 px. | No work viewport |
| `--input` | Assign one spare seat to the work viewport and allow input. Requires `--create`. | Read-only |
| `--cursor-duration MS` | Set the duration of a `move` in whole milliseconds from 0 to 1000. Requires `--input`. | `mcp_defaults.cursor_duration_ms` (default 0) |
| `--viewport NAME` | Share an existing viewport by name for viewing only. | No named share |
| `--share-current` | Pin the primary seat's viewport on the first shared observation. | No automatic selection |
| `--idle-timeout SECONDS` | Keep the seat and capture connections open between tool calls for this many seconds. Use a positive integer. | `mcp_defaults.idle_timeout_secs` (default 300) |
| `--config PATH` | Read `mcp_defaults` from this Axial settings file. | `$XDG_CONFIG_HOME/axial/config.yaml` (usually `~/.config/axial/config.yaml`) |

Specify at least one work or shared viewport. Choose at most one of `--viewport` and `--share-current`. Either can accompany `--create`.

Set `size` in `start` to override the initial size for one viewport. Set `duration_ms` in `move` to override the duration for one move. An explicit `"duration_ms":0` always moves instantly. Click, drag and scroll are unaffected.

### Use a work viewport

- Simultaneous interactive RD and MCP connections need two free spare seats.
- Call `start` with `{"viewport":"docs-review","seat":"Editor"}`. Omit `seat` for read-only work. For a portrait viewport, try adding `"size":[720,1280]`.
- With `--input`, use `viewports` to check camera names, resolutions, positions, zoom and visible areas. The `work` field identifies your camera. Listing another camera gives no permission to open it.
- Find a window ID with `windows` and reveal it with `move #12` in `wmc`. To search visually, use `viewport` to adjust zoom based on the image resolution and the area you want to see. See the [zoom example](../axial-mcp.md#finding-a-target-with-zoom).
- Call `observe` before acting. Use pixels from the top left of the current zoomed image for `act`. After each action use `wait` or `observe` to verify the result and get a fresh observation ID.
- To share your screen alongside work, add `--share-current` and pass `{"source":"shared"}` to `observe`. `wait` follows the same source. Shared IDs cannot authorize actions. Call `observe({})` to return to work before acting.
- In the `actions` list for `act`, use `{"op":"text","text":"日本語 🙂"}` to commit text to a compatible field or `{"op":"move","x":400,"y":300,"duration_ms":250}` for a timed move.
- Confirm external transfers and deletions before execution. If a physical lock or target loss ends access, restart the server from the host once the viewport is available.

Call `finish({})` when the task ends to release the seat and capture connections. The server also releases them after the idle interval set by `--idle-timeout`. Call `start` to create another work viewport. To share a display again after closing it, restart `axial-mcp` from the host.

Ending an MCP session leaves apps open. See [what to do if X11 apps quit when the temporary viewport disappears](workarounds.md#xwayland-output).

---

The following sections cover developer tools. Run the Python tools from the repository root. For scripted sessions, see the [test API](testing.md#adding-a-case).

## Viewport control GUI

Install GTK 4.8 or later and PyGObject. With at least two spare seats available, run these in separate terminals inside Axial.

```bash
python3 tools/viewport.py --claim alice
python3 tools/viewport.py --claim bob
```

1. Enter `work` and click **Create**. **List** shows existing names. **Select** previews a viewport without routing input to it.
2. Click **Attach** to direct input there. Click the preview to use the keyboard. **Set camera** sets the bottom-left corner in world coordinates.
3. Attach the other seat to `work` to try shared control. **Detach** each seat before using **Destroy** to remove the viewport.

For a fixed seat, start Axial with `--agent alice` and run `python3 tools/viewport.py --socket axial-alice.sock`. The preview requests a fresh image roughly every 150 ms.

## Assign a seat

Send `claim alice` on `axial-pool.sock`, followed by `create work` and `attach work` on the same connection. To share the camera, send `attach work` from another seat. Closing the connection returns a borrowed seat. Use `--agent NAME` for a fixed seat. With the pool enabled, `pool` and names starting with `reserved-` are reserved.

## Capture a viewport

Use `capture` for a snapshot or [receive a Wayland connection](../api/control.md#experimental) for continuous capture. The default `capture: true` opens the local read-only and capture sockets. Override it at startup with `--capture` or `--no-capture`.

## Socket protocol

See [Control API v1](../api/control.md) for a connection example, permissions, requests and data formats. For [applications using one Seat for input](workarounds.md#electron-seat), click the window from the Seat you want to use.
