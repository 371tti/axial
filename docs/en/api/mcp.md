# MCP tool reference

[日本語](../../jp/api/mcp.md) · [Contents](../index.md)

The [registered host](../integrations/mcp.md) talks to `axial-mcp` over stdio. The tools are [Experimental](overview.md). Initialization and `tools/list` reserve no seats or displays. Call the tools exposed by startup arguments in sequence with `tools/call`. Example `params` follow.

```json
{"name":"start","arguments":{"viewport":"work","seat":"Writer"}}
```

## Tools and permissions

Arguments are JSON objects. Use `{}` for no arguments. A trailing `?` in the table means optional. Unknown fields are rejected. Read results from `structuredContent`.

| Tool | Arguments | Result |
|---|---|---|
| `start` | `viewport`, `size?`, `seat` required for input and omitted for read-only access | `--create` only. Returns `source`, `viewport`, `seat` and actual `size` |
| `observe` | `source?`, `region?` | Cursor-free PNG image block and observation metadata |
| `wait` | `observation_id`, `timeout_ms?` (integer 1–5000, default 1000) | Fresh observation and boolean `changed` when pixels change in the same region or time expires |
| `finish` | None | `{"finished":true}`. Releases both captures, the seat, held inputs, image and ID. Windows remain |
| `viewports` | None | This and the following four tools require `--input`. Returns the work name in `work` and the [Control array](control.md) in `viewports` |
| `windows` | None | [Control](control.md) fields `view`, `grid` and `windows`. Neither list consumes an observation |
| `viewport` | `observation_id` and exactly one of `origin`, `delta` or `zoom` | Contents of `camera` after the operation |
| `wmc` | `observation_id`, `command` (one [WMC](../reference/wmc.md) line) | [Control placement result](control.md#experimental) |
| `act` | `observation_id`, `actions` (1–16 entries) | Sends input in order and returns the count `completed` |

With `--create`, call `start` first. Choose a new `viewport` name and a `seat` cursor label using 1–32 ASCII letters, digits, `-` or `_`. Retry conflicts with a different name. `size` is a positive integer `[width,height]` pair up to 3840 on the long side and 2160 on the short side. Odd sizes work. Omit it for the launch size. Insufficient GPU capacity or seats prevents creation.

## From observation to action

`observe` accepts `source` values `work` or `shared` (the host-selected read-only display). Work takes precedence by default. When only sharing, begin with `observe({})`. Optional `region` is an in-bounds integer `[left,top,width,height]` with positive dimensions and defaults to the full image. Read-only observations have `seat: null` and omit `camera`. With no focus, `focused_window` is `null`.

```json
{"source":"work","viewport":"work","seat":"Writer","size":[1280,720],"region":[400,200,500,300],"observation_id":"7","camera":{"origin":[0,0],"zoom":1,"pointer":[640,360],"focused_window":12}}
```

1. To click (120,100) in this crop, add its offset and send the `act` below. Points are relative to the full image's top left.
2. Check for repaint with `wait({"observation_id":"7"})`. Even on timeout the result includes `changed: false` and a fresh ID. Inspect the image to confirm the intended outcome.
3. Only the latest string ID across both sources is valid. Use a work ID once for one of `act`, `viewport` or `wmc`. It remains usable for `wait`. A shared ID works only for `wait`. Observe work again after viewing a share.

```json
{"name":"act","arguments":{"observation_id":"7","actions":[{"op":"click","x":520,"y":300},{"op":"key","keys":["Ctrl","A"]}]}}
```

To reveal and focus a known window, pass `move #12` as the `wmc` command. For camera movements, `origin` sets the 1× lower left and `delta` moves relative to it. Both take integer [World](overview.md) pairs and snap to the grid. `zoom` sets a centered absolute scale of 0.05–20. To center point (x,y) in a W×H image at zoom z, round `[(x-W/2)/z,(H/2-y)/z]` to integers for `delta`. To fit a centered w×h World area use approximately `min(W/w,H/h)`.

## Entries in actions

Specify `op` and the fields below. Use integer image pixels excluding the right and bottom edges. Durations are integer milliseconds.

| `op` | Arguments and effect |
|---|---|
| `move` | Move to `x,y`. `duration_ms?` is 0–1000, default from host. Zero is immediate |
| `click` | Move to `x,y`. `button?` is `left` (default), `right` or `middle`. `count?` is 1 (default) or 2. For a single click, hold for `duration_ms?` of 0–10000 (default 0) |
| `drag` | `path` is an array of 2–100 `[x,y]` points. Press left at the start and release at the end |
| `scroll` | At `x,y` send integer `dx,dy` of −1000 to 1000 steps each. Right and down are positive |
| `key` | `keys` has 1–5 distinct entries from `Ctrl`, `Alt`, `Shift`, `Super` and at most one ordinary key. `state?` is `tap` (default, press in order and release in reverse), `down` or `up`. Only `tap` supports `duration_ms?` of 0–10000 (default 0) |
| `text` | Commit `text` through [Control text input](control.md#experimental). After a click, wait for the app to activate the field before sending a separate call |

A `down` persists across calls. Send `up` using a fresh observation. The entire batch is validated before transmission, including duplicate presses and releases of unheld keys.

## Errors and cleanup

Check `isError: true` and `reason`. Validation and delivery failures in `act` also return `completed` and zero-based `failed_index`. Already delivered actions cannot be rolled back. Recheck state after failure or cancellation.

Call `finish({})` on completion or interruption. Idle expiry, disabling MCP and disconnection also release resources. Call `start` again to recreate a work viewport. Restart the process from the host to reuse a consumed share or reopen a source lost to a lock or removal.
