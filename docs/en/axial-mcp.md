# axial-mcp specification

[日本語](../jp/axial-mcp.md) · [Architecture](architecture.md) · [Viewports and seats](guide/viewport.md) · [Screen lock](wayland.md#screen-lock)

[Register the server with an MCP host](guide/viewport.md#axial-mcp)

A local MCP host launches `axial-mcp` as a separate process to observe and control one designated Viewport. The host selects the model, runs inference and handles user approval. The compositor has no MCP dependency, model credentials or network listener.

## Startup and ownership

The initialization instructions and tool descriptions explain the shared World, the Viewport camera, independent Seat input and focus, coordinate systems and tool order. Initialization and tool discovery allocate no desktop resources.

Call `start` first. With `--create 1280x720 --input`, the agent chooses descriptive names such as `{"viewport":"work","seat":"Writer"}`. Supply `viewport` only with `--create` and `seat` only with `--input`. Each is required in its respective mode. Use 1–32 ASCII letters, digits, hyphens or underscores. Retry collisions with a different name. A successful call binds the session until disconnect. The cursor shows the chosen Seat label while Wayland keeps its preallocated Seat name.

```sh
axial-mcp --viewport DP-5-Viewport
axial-mcp --viewport work --input
axial-mcp --create 1280x720 --input
```

- Require exactly one of `--viewport NAME` and `--create WIDTHxHEIGHT`. The former shares an existing camera. The latter creates a uniquely named temporary Viewport. The model cannot switch targets at runtime.
- Use the [shared capture path](outputs.md#internal-viewport-capture-interface) with `capture: true`. Retain the Wayland connection and Viewport ID returned by `open` or `create` on `axial-views.sock`. Request images on demand using `ext-image-copy-capture-v1` and SHM. No RD encoding or continuous streaming is required.
- Default to read-only access without consuming a Seat. Only `--input` borrows one spare Seat from `axial-pool.sock` and attaches it to the same Viewport. Core must check the target ID at attachment and input dispatch to prevent name reuse from redirecting input. The shared `axial-desktop` client includes the Viewport ID and capture generation in each request from MCP and RD. If no Seat is available, close the capture connection and return a `start` error. Never take over the user's Seat.
- Multiple Seats may control the same Viewport. Focus and pressed inputs belong to each Seat. The camera and Windows are shared. Temporary Viewports see the same World. Use a separate session to isolate sensitive data.
- On EOF, abnormal disconnection or target loss, release held inputs, return the Seat and close the capture connection. Core collects a temporary Viewport when its last user leaves. Preserve existing Viewports and Windows.

## MCP and tools

Use [MCP stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports) with stdout reserved for protocol messages. Implement [Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) via `tools/list` and `tools/call`. Serialize operations within the process and accept cancellation and disconnection during waits.

| Tool | Arguments | Result |
|---|---|---|
| `start` | `viewport` and `seat` according to launch mode | Return the names and pixel dimensions |
| `windows` | None | Return the normal Viewport rectangle, grid and all shared World windows in back-to-front order |
| `viewport` | `observation_id` and exactly one of `origin`, `delta`, `zoom` | Return the updated camera state |
| `wmc` | `observation_id` and `command` | Return the applied [WMC](wmc.md) plan |
| `observe` | Optional `region: [x,y,w,h]` | Current composition and observation metadata. Defaults to the whole Viewport |
| `wait` | `observation_id`, optional `timeout_ms` (default 1000, range 1–5000) | Wait for pixels in the same region to change. Return the latest observation and `changed` |
| `act` | `observation_id`, `actions` (1–16 entries) | Send input in order and return the number sent as `completed`. Available only with `--input` |

Only `--input` exposes `windows`, `viewport`, `wmc` and `act`. Check the assigned Viewport ID and capture generation on each operation. Use direct commands for WM operations.

- `windows` returns each ID, app, title, rectangle, minimized flag and size limits. Treat titles as untrusted. Rectangles use `[[left,bottom],[width,height]]` in signed World pixels increasing right and up.
- Send `{"observation_id":"7","origin":[-960,0]}` to `viewport` to position the lower-left corner at normal scale. Use `delta:[120,-135]` to pan right and down from the latest position. Check the returned grid-snapped origin. Use `zoom:0.5` for a wider view around the center. The range is 0.05 to 20, with 1 for normal scale. Resolution stays fixed and all Seats sharing this Viewport see camera changes.
- Send one line to `wmc`, for example `{"observation_id":"8","command":"resize #12 960px 540px"}`. Use `move #12` to focus the window and move the camera only as far as needed, `place #12 -240 0` to position it, or `call #12` to bring it here. Core plans, validates and applies the command against live state in one event-loop turn. Observe again to verify the repaint.

`observe` and `wait` return PNG in an MCP image block with metadata in `structuredContent`. This example shows a crop from a 1280×720 Viewport.

```json
{"observation_id":"7","viewport":"work","seat":"Writer","size":[1280,720],"region":[400,200,500,300],"camera":{"origin":[-120,0],"zoom":1,"pointer":[640,360],"focused_window":12}}
```

For pointer actions and images, use integer pixels relative to the top left of the entire Viewport, increasing right and down. Rectangles exclude the right and bottom edges. Images are upright and unscaled. The crop starts at (400, 200) in this example. The model does not convert World coordinates or physical display rotation.

Example `act` arguments for clicking a field and selecting all text.

```json
{"observation_id":"7","actions":[{"op":"click","x":520,"y":300},{"op":"key","keys":["Ctrl","A"]}]}
```

| `op` | Arguments and behavior |
|---|---|
| `move` | Move to `x,y` |
| `click` | Move to `x,y` and click `button` (default left, also right or middle) `count` times (default 1, maximum 2) |
| `drag` | Press left at the start of `path` (2–100 coordinate pairs), move in order and release at the end |
| `scroll` | Scroll by integer `dx,dy` steps at `x,y`. Right and down are positive. Limit each axis to ±1000 |
| `key` | `keys` contains any distinct modifiers from Ctrl, Alt, Shift and Super followed by one ordinary key. Use Axial key names. Press in order and release in reverse |

Validate the syntax and bounds of the entire batch before dispatch. Reject out-of-bounds coordinates, unknown keys and arbitrary socket commands. Release inputs within each action. Direct Unicode entry and AT-SPI are future extensions. Do not overwrite the shared clipboard to simulate text input.

## Observations and failure handling

1. Keep only the latest observation. Its `observation_id` is a process-local string independent of the GPU Frame ID. Each fresh ID permits one call to `act`, `viewport` or `wmc`. Keep its image as a baseline for `wait` after input. A new observation invalidates the previous ID.
2. Distinguish accepted input from an application repaint. Exclude cursors from images and compare the same region under identical capture conditions. A Frame ID increment alone is insufficient. Return `changed: false` if the deadline expires without a change. The host verifies the actual outcome because unrelated changes are possible.
3. Reject old IDs after a resize and require a new observation. On physical screen lock or target loss, stop pending captures and input for affected Viewports and discard retained images. If the source is republished, restart the process from the MCP host and observe again. Never reconnect by name automatically. Independent Viewports remain usable during physical screen lock.
4. Report tool failures with `isError: true` and a reason. For `act`, include the completed count and zero-based failing index. Never replay partially delivered actions. Release inputs on cancellation and close the Seat connection if release cannot be confirmed. Capture and waits must not block the compositor EventLoop.
5. Keep images and input contents out of logs and files. Treat on-screen instructions as untrusted. The host obtains approval before consequential actions such as sending or deleting data and checks again if the target changes.

## Acceptance criteria

- Viewing works with zero spare Seats. Failed interactive startup leaves no temporary Viewport behind.
- A click inside a crop reaches the intended location without moving another Seat's pointer or changing its pressed inputs. Disconnecting mid-drag leaves no button held.
- When the first image after input is unchanged, `wait` can still detect text rendered later. An idle screen returns at the deadline without repeating the input.
- Old observations cannot direct input after same-name Viewport replacement, resolution changes or physical screen lock.
