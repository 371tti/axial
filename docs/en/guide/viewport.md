# Viewports and seats

[日本語](../../jp/guide/viewport.md) · [User guide](../guide.md)

A viewport shows part of the workspace. A seat groups input devices such as a keyboard and pointer. Several seats can control the same viewport, and you can reserve a seat without attaching it to one.

**Hold Mod to see the names and icons on other viewport outlines.** A monitor marks a physical display, a robot marks MCP, a monitor with an arrow marks RD, and overlapping rectangles mark other virtual displays. Sharing an existing viewport keeps its icon. Match a cursor to the outline of the same color to identify its source viewport.

Cursors from other viewports carry the name of the seat operating them. Your own name appears when multiple seats operate your viewport.

For GUI applications that discover seats only at startup, `preallocated_seats: 2` advertises two spare seats. The default is one. Reserving seats neither creates more shared screens nor limits the number of viewports.

## Assign a seat

Connect to `$XDG_RUNTIME_DIR/axial-pool.sock` and send `claim alice` followed by a newline. A response such as `OK reserved-1` gives you an unattached seat. Send `create work` and `attach work` on the same connection. Another seat can also `attach work`. The name lasts for the connection. A full pool closes the connection. Disconnecting returns the seat. When the pool is enabled, `pool` and names starting with `reserved-` are reserved for internal use and cannot be used with `--agent`.

## Capture a viewport

The default `capture: true` opens `$XDG_RUNTIME_DIR/axial-views.sock` for processes of the same user. Set `capture: false` to disable it. `--capture` and `--no-capture` override this at startup. Terminate each command with a newline.

- `list` returns `OK` followed by viewport names.
- `create work 1920x1080` creates a temporary viewport. Append `mcp` or `rd` to select the creator icon. This has no effect on input or capture permissions. `open work` shares an existing camera and resolution. `current` opens the local primary seat’s active viewport. All three send a Wayland connection using `SCM_RIGHTS` with the first byte `F`, followed by a line containing `ID wl_output_name WIDTHxHEIGHT GENERATION NAME`. Errors begin with `ERR`.
- Only the selected output is visible on this connection. Capture it with `ext-image-copy-capture-v1` and close the connection when done. For input, claim a seat separately and send `target ID GENERATION attach work`. Prefix each subsequent input with `target ID GENERATION` so Core rejects it when the capture source changes. A temporary viewport disappears once its last viewer, recorder and seat have left. Its windows remain.

## axial-mcp

Both installers provide `/usr/bin/axial-mcp` and offer registration with ChatGPT or Codex.

Register the following command and arguments with an MCP host running as the same user and with the same `XDG_RUNTIME_DIR` as Axial. The host starts a separate process on demand and communicates over stdio. No startup entry in Axial is needed.

If you opt in during `./install.sh`, the installer adds `axial` to the current user's shared ChatGPT Desktop and Codex settings with the arguments below. Automatic registration requires an interactive terminal, `jq` and the Codex CLI (standalone or bundled with ChatGPT). **The temporary viewport can see and control existing windows.** Log back into the updated Axial session before starting the host.

Hosts that filter the environment can cause startup to fail with `missing XDG_RUNTIME_DIR`. The installer explicitly registers the login session's `XDG_RUNTIME_DIR`. Rerunning `./install.sh` refreshes this path only for an unchanged installer-managed entry. Restart the MCP server in the host after changing the registration.

For manual registration, use the following settings. If the host does not pass through `XDG_RUNTIME_DIR`, set it in the server environment to the output of `printenv XDG_RUNTIME_DIR`. For a local release build, set `command` to the absolute path of `target/release/axial-mcp`. Update Axial and the RD server to the same build before starting the session.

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

- Keep `capture: true` and `mcp: true` (both defaults). After re-enabling MCP, call `start` again for a work session. Restart `axial-mcp` to authorize an existing display again after sharing it.
- To share your screen for viewing only, set `"args": ["--share-current"]` and begin with `observe`. This pins the active display at the first shared capture and uses no seat. To select by name, use `["--viewport", "DP-5-Viewport"]` instead.
- `--input` requires `--create` and uses one spare seat. Set `preallocated_seats: 2` or higher for simultaneous interactive RD and MCP connections.
- With the example above, call `start` with `{"viewport":"docs-review","seat":"Editor"}`. Omit `seat` for read-only work. We recommend 1280×720. To override the size at creation, add e.g. `"size":[1921,1081]`. The long side can be up to 3840 pixels and the short side up to 2160, including portrait orientation.
- With `--input`, use `viewports` to check camera names, resolutions, positions, zoom and visible areas. The `work` field identifies your camera. Listing another camera gives no permission to open it.
- Find a window ID with `windows` and reveal it with `move #12` in `wmc`. To search visually, use `viewport` to adjust zoom based on the image resolution and the area you want to see. See the [zoom example](../axial-mcp.md#finding-a-target-with-zoom).
- Call `observe` before acting. Use pixels from the top left of the current zoomed image for `act`. After each action use `wait` or `observe` to verify the result and get a fresh observation ID.
- To share your screen alongside work, add `--share-current` and pass `{"source":"shared"}` to `observe`. `wait` follows the same source. Shared IDs cannot authorize actions. Call `observe({})` to return to work before acting.
- In the `actions` list for `act`, use `{"op":"text","text":"日本語 🙂"}` to commit text to a compatible field or `{"op":"move","x":400,"y":300,"duration_ms":250}` for a timed move.
- Temporary viewports share existing windows. Use only where you can share the screen with your host. Confirm external transfers and deletions before execution. If a physical lock or target loss ends access, restart the server from the host once the viewport is available.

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

## Socket protocol

- `preallocated_seats: 0` disables the pool socket. The default `seat0` socket grants read-only access to the primary viewport. `--agent NAME` creates an additional seat and attaches it to a new viewport of the same name. In headless mode only, `--agent seat0` enables input and capture on the primary viewport.
- Seats share windows and application state. Enable these sockets only in a trusted environment because other processes running as your user can connect. For [applications using one Seat for input](workarounds.md#electron-seat), click the window from the Seat you want to use.
- Connect via a Unix stream socket at `$XDG_RUNTIME_DIR/axial-NAME.sock`. The primary name is `seat0`. Other names consist of 1–32 alphanumeric characters, underscores or hyphens. Each seat accepts one connection at a time. Disconnecting releases held keys and buttons.
- Send one request per line, up to 24128 bytes including the newline. Replies are one line beginning with `OK` and values or `ERR` and a reason. A successful `capture` instead returns `BGRA8 WIDTH HEIGHT FRAME_ID` and then `width × height × 4` tightly packed bytes starting at the top left. This does not confirm presentation on a physical display.

| Request | Effect |
|---|---|
| `list` | List viewport names separated by spaces |
| `target ID GENERATION viewports` | Verify the work target and return a JSON array of viewport metadata excluding locked physical outputs |
| `create NAME` | Create a viewport for external capture at the primary resolution without changing the attachment |
| `destroy NAME` | Remove an external viewport with no attached seats and stop its streams |
| `attach NAME` | Route an additional seat to a viewport, e.g. `DP-5-Viewport` |
| `detach` | Remove the input assignment while keeping the seat and viewport |
| `info` | Return width, height, pointer X/Y, bottom-left world X/Y, temporary zoom and focused window ID (0 if none) |
| `capture` / `capture NAME` | Capture the composition including cursors. Additional seats can name a viewport even when unattached, without changing the input target. Read-only sockets can capture only the primary viewport. |
| `view X Y` | Set the bottom-left corner in integer world coordinates. The central grid aligns to the nearest intersection. |
| `move X Y` | Move to absolute screen coordinates |
| `motion DX DY` | Send relative motion. Right and down are positive. Fractional values are allowed. |
| `button 272 down` / `button 272 up` | Send an evdev mouse button (272 left, 273 right) |
| `key 30 down` / `key 30 up` | Send an evdev key (30 is A) |
| `scroll DX DY` | Send horizontal and vertical wheel steps. Right and down are positive. |
| `target ID GENERATION text JSON_STRING` | Verify the target and generation and commit to the active text-input-v3 field. Use 1–4000 UTF-8 bytes without NUL. |
