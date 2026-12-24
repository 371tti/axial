# Viewports and seats

[日本語](../../jp/guide/viewport.md) · [User guide](../guide.md)

[Use MCP](#axial-mcp) · [Control GUI](#viewport-control-gui) · [Assign a seat](#assign-a-seat) · [Capture](#capture-a-viewport) · [Control socket](../api/control.md)

A **viewport** is a camera onto part of the desktop. A **seat** groups input devices such as a keyboard and pointer. Several seats can operate one viewport. You can also reserve a seat before choosing a viewport.

![Holding Mod reveals the Design and Editor viewports and the cursors for Iris and Atlas](../../assets/screenshots/mcp-cursors.png)

Hold **Mod** to reveal the other viewports. In this example **Iris** operates **Design** on the left, while **Atlas** operates **Editor** on the right. The tab names the viewport and the cursor tag names the seat. Your standard pointer is the black arrow with a white outline. It also shows a name when several seats operate your viewport.

The robot marks a viewport created by MCP. A monitor marks a physical display, a monitor with an arrow marks RD, and overlapping squares mark other virtual displays. Sharing an existing viewport keeps its icon.

For GUI applications that discover seats only at startup, `preallocated_seats: 2` advertises two spare seats. The default is one. Reserving seats neither creates more shared screens nor limits the number of viewports.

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

### Use a work viewport

- `--input` requires `--create` and uses one spare seat. Set `preallocated_seats: 2` or higher for simultaneous interactive RD and MCP connections.
- With the example above, call `start` with `{"viewport":"docs-review","seat":"Editor"}`. Omit `seat` for read-only work. We recommend 1280×720. To override the size at creation, add e.g. `"size":[1921,1081]`. The long side can be up to 3840 pixels and the short side up to 2160, including portrait orientation.
- With `--input`, use `viewports` to check camera names, resolutions, positions, zoom and visible areas. The `work` field identifies your camera. Listing another camera gives no permission to open it.
- Find a window ID with `windows` and reveal it with `move #12` in `wmc`. To search visually, use `viewport` to adjust zoom based on the image resolution and the area you want to see. See the [zoom example](../axial-mcp.md#finding-a-target-with-zoom).
- Call `observe` before acting. Use pixels from the top left of the current zoomed image for `act`. After each action use `wait` or `observe` to verify the result and get a fresh observation ID.
- To share your screen alongside work, add `--share-current` and pass `{"source":"shared"}` to `observe`. `wait` follows the same source. Shared IDs cannot authorize actions. Call `observe({})` to return to work before acting.
- In the `actions` list for `act`, use `{"op":"text","text":"日本語 🙂"}` to commit text to a compatible field or `{"op":"move","x":400,"y":300,"duration_ms":250}` for a timed move.
- Confirm external transfers and deletions before execution. If a physical lock or target loss ends access, restart the server from the host once the viewport is available.

Call `finish({})` when the task ends. After 5 minutes without a tool call the server also releases the seat and capture connections automatically. Use `--idle-timeout 600` for 10 minutes. Call `start` to create another work viewport. To share a display again after closing it, restart `axial-mcp` from the host.

---

The following sections cover developer tools. Run the Python tools from the repository root. For scripted sessions, see the [test API](testing.md#adding-a-case).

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

## Assign a seat

Send `claim alice` on `axial-pool.sock`, followed by `create work` and `attach work` on the same connection. To share the camera, send `attach work` from another seat. Closing the connection returns a borrowed seat. Use `--agent NAME` for a fixed seat. With the pool enabled, `pool` and names starting with `reserved-` are reserved.

## Capture a viewport

Use `capture` for a snapshot or [receive a Wayland connection](../api/control.md#experimental) for continuous capture. The default `capture: true` opens the local read-only and capture sockets. Override it at startup with `--capture` or `--no-capture`.

## Socket protocol

See [Control API v1](../api/control.md) for a connection example, permissions, requests and data formats. For [applications using one Seat for input](workarounds.md#electron-seat), click the window from the Seat you want to use.
