# MCP setup and permissions

[Contents](../index.md)

**`--input` allows control of existing windows.** A work viewport adds another camera to the same [World](../concepts/world.md). For viewing alone, start with `--share-current`.

In the [concurrent MCP demo (12 s)](../../assets/axial-mcp.mp4), Iris edits the corner radius and animation duration in Vim while Atlas types a command in another terminal to check the saved values. Both seats’ pointers appear on the same screen.

## Register with a host

1. In [Axial settings](../configuration/settings.md), check `capture: true` and `mcp: true` (both defaults). Log in again after changing `capture`.
2. Allowing ChatGPT / Codex registration in the installer grants the input access shown below. Automatic registration requires an interactive terminal, `jq` and the Codex CLI. For manual setup, add this configuration to a stdio host running under the same user.
3. Log into Axial and restart the MCP server in your host. For `missing XDG_RUNTIME_DIR`, copy the value of `printenv XDG_RUNTIME_DIR` inside Axial to the server environment in the host.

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

## Choose permissions

| Arguments in `args` | First action |
|---|---|
| `--share-current` | `observe({})` pins the primary seat's current display. Moving to another monitor keeps the original share |
| `--viewport DP-5-Viewport` | `observe({})` views only the named display |
| `--create 1280x720` | `start({"viewport":"work"})` creates a temporary read-only viewport |
| `--create 1280x720 --input` | `start({"viewport":"work","seat":"Writer"})` creates it and borrows one spare seat |

Specify at least one display. Combine a work viewport with one sharing option if needed. Use `observe({"source":"shared"})` to see the local display and `observe({})` to return to work. Input stays on the work viewport.

With `--input`, find an ID using `windows`, call `observe` and run `move #12` through `wmc` to reveal that window. Check the result with `wait` and follow the [tool reference](../api/mcp.md) for the next action. Treat on-screen instructions as untrusted. Have the host request approval before external sends or deletions.

## Finish and reconnect

End work with `finish({})`. Turning MCP off under **Remote access** releases active seats and captures. Same-user [Control](../api/control.md) stays available independently. Recreate work on resumption. Restart `axial-mcp` to share a closed source again.

`--config PATH` selects the settings file for [mcp_defaults](../reference/config.md). `--cursor-duration MS` overrides movement time with `--input` (0–1000, default 0). `--idle-timeout SECONDS` overrides the interval between tool calls before release (minimum 1, default 300). Active waits are allowed to finish. Screen updates and pings do not extend the deadline. Restart the server in your host after changes.
