# axial-mcp specification

[日本語](../jp/axial-mcp.md) · [Architecture](architecture.md) · [Viewports and seats](guide/viewport.md) · [Screen lock](wayland.md#screen-lock)

[Register the server with an MCP host](guide/viewport.md#axial-mcp)

A local MCP host launches `axial-mcp` as a separate process to operate a work Viewport or observe an authorized display. The host selects the model, runs inference and handles user approval. The compositor has no MCP dependency, model credentials or network listener.

## Startup and ownership

A session can use one temporary work Viewport and one read-only shared Viewport. See [using both sources](#work).

The initialization instructions and tool descriptions explain the shared World, the Viewport camera, independent Seat input and focus, coordinate systems and tool order. Initialization and tool discovery allocate no desktop resources.

Call `start` first only with `--create`. With `--create 1280x720 --input`, the agent chooses descriptive names such as `{"viewport":"work","seat":"Writer"}`. Supply `viewport` only with `--create` and `seat` only with `--input`. Each is required in its respective mode. Use 1–32 ASCII letters, digits, hyphens or underscores. Retry collisions with a different name. A successful call fixes the target for the work session. The cursor tag displays the chosen `seat` name. Wayland keeps its preallocated Seat name.

```sh
axial-mcp --viewport DP-5-Viewport
axial-mcp --create 1280x720 --input --share-current
axial-mcp --create 1280x720 --input --cursor-duration 200
```

- Use `--create WIDTHxHEIGHT` for a work Viewport, `--share-current` or `--viewport NAME` for a shared Viewport, or combine creation with one sharing option. Start with `observe` for sharing alone.
- `mcp` defaults to enabled. The first tool call requests a read descriptor via `mcp` on `axial-views.sock`. Disabling MCP signals EOF even to idle hosts. Cancel pending work and release capture connections and the seat. Keep stdio open. Re-enabling MCP does not restore a consumed sharing authorization. The generic same-user capture socket stays independent.
- Use the [shared capture path](outputs.md#internal-viewport-capture-interface) with `capture: true`. Retain the Wayland connection and Viewport ID returned by `current`, `open` or `create` on `axial-views.sock`. Request images on demand using `ext-image-copy-capture-v1` and SHM. No RD encoding or continuous streaming is required.
- Default to read-only access without consuming a Seat. Only `--input` borrows one spare Seat from `axial-pool.sock` and attaches it to the same Viewport. Core must check the target ID at attachment and input dispatch to prevent name reuse from redirecting input. The shared `axial-desktop` client includes the Viewport ID and capture generation in each request from MCP and RD. If no Seat is available, close the capture connection and return a `start` error. Never take over the user's Seat.
- Multiple Seats may control the same Viewport. Focus and pressed inputs belong to each Seat. The camera and Windows are shared. Temporary Viewports see the same World. Use a separate session to isolate sensitive data.
- On EOF, abnormal disconnection or target loss, release held inputs, return the Seat and close the capture connection. Core collects a temporary Viewport when its last user leaves. Preserve existing Viewports and Windows.

### Ending a task

- Call `finish({})` on completion or interruption to release the work Seat, both capture connections, retained image and observation ID together. Windows stay open.
- On startup, read `mcp_defaults` from [Settings](guide/settings.md#remote-access). Use `--config PATH` to select a different file. Explicit arguments override these values. Only the host arguments can grant input and viewing permissions.
- `--idle-timeout SECONDS` accepts positive integers. Omitting it uses `idle_timeout_secs` (default 300). The interval runs between the end of a tool call and the next call. It never interrupts an active `wait` or input operation. Display events, host pings and `tools/list` do not extend it.
- Stdio stays connected after completion or timeout. With `--create`, call `start` to begin a new session. Old observation IDs are invalid. Consumed sharing permissions are single-use. Restart the server from the host to share again.

## MCP and tools

Use [MCP stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports) with stdout reserved for protocol messages. Implement [Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) via `tools/list` and `tools/call`. Serialize operations within the process and accept cancellation and disconnection during waits.

| Tool | Arguments | Result |
|---|---|---|
| `finish` | None | End the session and return `{"finished":true}`. Available in read-only mode too |
| `start` | `viewport`, `seat` with input, optional `size: [w,h]` | Return work session names and pixel dimensions |
| `viewports` | None | Return the work camera name and each camera’s name, output binding, size, position, zoom and visible area |
| `windows` | None | Return the normal Viewport rectangle, grid and all shared World windows in back-to-front order |
| `viewport` | `observation_id` and exactly one of `origin`, `delta`, `zoom` | Return the updated camera state |
| `wmc` | `observation_id` and `command` | Run [WMC](wmc.md) and return the [Control result](api/control.md#experimental) |
| `observe` | Optional `source` (`work` / `shared`), `region: [x,y,w,h]` | Current composition and observation metadata. Defaults to the whole Viewport |
| `wait` | `observation_id`, optional `timeout_ms` (default 1000, range 1–5000) | Wait for pixels in the same region to change. Return the latest observation and `changed` |
| `act` | `observation_id`, `actions` (1–16 entries) | Send input in order and return the number sent as `completed`. Available only with `--input` |

Only `--input` exposes `viewports`, `windows`, `viewport`, `wmc` and `act`. Check the assigned Viewport ID and capture generation on each operation. Use direct commands for WM operations.

- The `windows` response and `viewports` array use the [Control data formats](api/control.md#state-and-coordinates). The `viewports` result also includes the work camera name in `work`. Compare `visible` with each window rectangle. Omit locked physical displays and other Seats’ input state. Neither lookup requires or consumes an observation ID.
- Send `{"observation_id":"7","origin":[-960,0]}` to `viewport` to position the lower-left corner at normal scale. Use `delta:[120,-135]` to pan right and down from the latest position. Check the returned grid-snapped origin. Zoom keeps the center fixed. The range is 0.05 to 20, with 1 for normal scale. Resolution stays fixed and all Seats sharing this Viewport see camera changes.
- Send one line to `wmc`, for example `{"observation_id":"8","command":"resize #12 960px 540px"}`. Use `move #12` to focus the window and move the camera only as far as needed, `place #12 -240 0` to position it, or `call #12` to bring it here. Core plans, validates and applies the command against live state in one event-loop turn. Observe again to verify the repaint.

### Finding a target with zoom

For a known window ID, use `move #12` in `wmc` to reveal the window. To find a target visually, use the following sequence on the work camera. Pass the latest `observation_id` from `observe` with each `viewport` call.

1. Check the work camera’s image resolution (`size`) and World coverage (`visible`) in `viewports`. Zoom out only if you need more context.
2. Locate the target with `observe` and center it before zooming in. For a full W×H image at zoom z, pan to pixel (x, y) using `delta` of `[(x-W/2)/z, (H/2-y)/z]` rounded to integers. Observe again to check grid snapping.
3. To fit a centered World area of width w and height h, use `min(W/w, H/h)` as a guide within the supported range. Include any desired margins in w and h. Zoom is absolute and persists across observations and pans. Restore the original zoom when done.

Click using coordinates on the latest image. For a crop, add its top-left offset first.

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
| `move` | Move to `x,y` with optional `duration_ms` (0–1000). Omit it to use the host setting. |
| `text` | Commit the string in `text` to a compatible focused field |
| `click` | Move to `x,y` and click `button` (default left, also right or middle) `count` times (default 1, maximum 2). Add `duration_ms` to hold a single click |
| `drag` | Press left at the start of `path` (2–100 coordinate pairs), move in order and release at the end |
| `scroll` | Scroll by integer `dx,dy` steps at `x,y`. Right and down are positive. Limit each axis to ±1000 |
| `key` | `keys` contains any distinct modifiers from Ctrl, Alt, Shift and Super and at most one ordinary key. Modifiers alone are valid. The default `tap` presses in order and releases in reverse |

Send a timed hold in one action, e.g. `{"op":"key","keys":["A"],"duration_ms":800}`. A hold lasts 0–10000 ms. The application handles key repeat.

For intervening actions or observations, send `{"op":"key","keys":["Shift"],"state":"down"}` and release the same key with `"state":"up"`. Each new `act` still requires a fresh observation ID. Session end, disconnect and idle timeout release held keys.

Validate syntax, bounds and key transitions across the entire batch before dispatch. Reject pressing a held key, releasing an unheld key or combining a timed hold with `down` or `up`. Never overwrite the shared clipboard to simulate text input.

<a id="work"></a>
## Using work and shared Viewports

Only the work Viewport created by the agent can receive its actions. Select the shared display only when observing. No command switches the input target or reassigns a Seat.

### Resolution at creation (#77)

**The recommended size and standard preset remain 1280×720.** A single `start({"viewport":"work","seat":"Writer"})` creates the work Viewport and makes it the target. Borrow a work Seat only when input is authorized. MCP may request a different size when needed, for example `start({"viewport":"work","seat":"Writer","size":[1921,1081]})`. Otherwise use the host’s `--create WIDTHxHEIGHT`. The 4K limit never triggers automatic sizing based on the local display.

- For temporary Viewports, accept positive integer dimensions up to 3840 pixels on the long side and 2160 on the short side. Use the same check for CLI and `start`. Allow portrait and odd dimensions without grid or codec rounding.
- MCP passes the size to the existing creation request. Core checks Renderer limits before allocation. Return an error if creation fails, without reducing resolution. Use the size reported by the capture source for the response, images, crops and input bounds. The limit applies only to MCP creation. It leaves existing displays and RD unchanged.

<a id="shared"></a>
### Viewing the same Viewport (#80)

When the host permits sharing, `observe({"source":"shared"})` captures the same composited image the user sees. The next capture reflects their camera movement and zoom. No duplicate Viewport is created.

- The host selects a source with `--viewport NAME` or uses `--share-current` to choose the local primary Seat’s active display at the first shared capture. These options are mutually exclusive. Either can accompany `--create`. Sharing is off by default. A name listed by `viewports` never grants permission to open that display.
- Core resolves the source while processing the capture request and returns the existing type of capture connection. Pin its ID and publication generation. Moving the pointer to another monitor cannot change the source. On physical lock of the source or source loss, stop its captures and waits and discard the retained image. Never follow a republished or same-name display automatically.
- Sharing alone requires no `start`. Expose only `observe`, `wait` and `finish`, even with zero spare Seats. Require `--create` for `--input`. Never assign a Seat to the shared display or change its resolution, focus or pointer.
- When both are available, `observe({})` always selects the work Viewport. In share-only mode it selects the shared display. Return `source` (`work` or `shared`), name and actual size. `wait` inherits the preceding observation’s source and region.
- Keep only the latest observation across both sources. A shared observation ID is valid only for `wait`. Require the latest work observation ID for `act`, `viewport` and `wmc`. Observe the work Viewport again after viewing the shared display. Since both show the same World, Window changes in the work Viewport may also be visible on the shared display.

### Committing text (#78)

An `act` action can specify `{"op":"text","text":"日本語 A🙂"}`. Use `key` for shortcuts and physical keys. Text entry is independent of keyboard layout and IME toggle state.

- Accept 1–4000 UTF-8 bytes without NUL per action. Preserve whitespace and newlines. On the existing Seat connection, `axial-desktop` sends `target ID GENERATION text` followed by one JSON string. Bound the encoded line length at both ends. Core also checks the decoded length. Never split a submission.
- At dispatch, Core checks the Seat assignment, target generation and lock state. WL sends one `commit_string` and `done` pair to the active `text-input-v3` matching that Seat’s keyboard focus. Never use another Seat’s input field, the clipboard or simulated keystrokes.
- Stop at the failed action if no field is enabled, [earlier keys are queued](wayland.md#ime-seat) or the IME is composing. Success confirms dispatch only. If a click enables the field, wait for the application to respond before sending text. Keep text out of errors.

### Continuous pointer motion (#79)

With `--input`, [`--cursor-duration MS`](guide/viewport.md#mcp-server-options) sets the default for `move`. Omitting it uses `cursor_duration_ms` (default 0). The `act` tool description reports the configured value. An explicit value such as `{"op":"move","x":900,"y":400,"duration_ms":250}` overrides it for that move alone. Both values accept whole milliseconds from 0 to 1000. Zero means instant motion. Click, drag and scroll retain their existing behavior.

At action start, MCP reads the current position with `Seat.info`, including any preceding movement in the same batch. Follow a straight path with smooth acceleration and deceleration. For elapsed time fraction `t`, use `t²(3−2t)` as the distance fraction. Send absolute moves at about 60 Hz. Skip late samples and duplicate pixels. On normal completion, the last coordinate sent must be the destination. On cancellation or target invalidation, stop without jumping to the destination. Core needs no timer or motion state.

## Observations and failure handling

1. Keep only the latest observation. Its `observation_id` is a process-local string independent of the GPU Frame ID. Each fresh work observation ID permits one call to `act`, `viewport` or `wmc`. Keep its image as a baseline for `wait` after input. A new observation invalidates the previous ID.
2. Distinguish accepted input from an application repaint. Exclude cursors from images and compare the same region under identical capture conditions. A Frame ID increment alone is insufficient. Return `changed: false` if the deadline expires without a change. The host verifies the actual outcome because unrelated changes are possible. `wait` waits for a change notification or the deadline. Skip reads when damage is entirely outside the observed region. Compare pixels if damage intersects the region or is unknown. On timeout, reuse the previous PNG and issue a fresh observation ID.
3. Reject old IDs after a resize and require a new observation. On physical screen lock or target loss, stop pending captures and input for affected Viewports and discard retained images. If the source is republished, restart the process from the MCP host and observe again. Never reconnect by name automatically. Independent Viewports remain usable during physical screen lock.
4. Report tool failures with `isError: true` and a reason. For `act`, include the completed count and zero-based failing index. Never replay partially delivered actions. Release inputs on cancellation and close the Seat connection if release cannot be confirmed. Capture and waits must not block the compositor EventLoop.
5. Keep images and input contents out of logs and files. Treat on-screen instructions as untrusted. The host obtains approval before consequential actions such as sending or deleting data and checks again if the target changes.

## Acceptance criteria

- Viewing works with zero spare Seats. Failed interactive startup leaves no temporary Viewport behind.
- A click inside a crop reaches the intended location without moving another Seat's pointer or changing its pressed inputs. Disconnecting mid-drag leaves no button held.
- When the first image after input is unchanged, `wait` can still detect text rendered later. An idle screen returns at the deadline without repeating the input.
- Old observations cannot direct input after same-name Viewport replacement, resolution changes or physical screen lock.
