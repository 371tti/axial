# WMC syntax

[日本語](../../jp/reference/wmc.md) · [Contents](../index.md)

The [palette](../controls/wmc.md) targets the seat and Viewport that opened it. `#12` stands for a Window ID. See [Control](../api/control.md) for the subset available to external clients.

## Find a target

Names, titles and executable names match case-insensitively. Exact matches precede prefixes, then substrings. Ties favor recently focused windows on this seat. Filter with `name:` `app:` `title:` `proc:` `pid:` `tag:` `type:`. Spaces combine conditions, as in `app:firefox title:"API Guide"`.

Tab completes to a reference such as `Firefox#12`. The trailing ID identifies the window at execution. Closing a window removes entries referencing it from every seat’s history.

## Layout expressions

```text
call #12 | #24
call #12 | (#24 / #37):6
call _ | (#12 + #24)
```

1. `|` runs left to right, `/` bottom to top. Group mixed operators with parentheses.
2. On a 16-column display, fix the right group to six columns, #24 below #37. `:number` counts cells along the split axis. At 3840 px wide the default grid has 32 columns, so the right group needs at least ten columns. Replace `:6` with `:10` or more, or omit the fixed span.
3. `_` leaves space. `+` stacks windows with the last in front.

`call #12` alone fills the view’s grid. Each window needs the greater of 30% of all columns rounded to the nearest cell and the app’s minimum width. Minimum sizes can extend the layout right or up. Duplicate IDs, undersized fixed spans and exceeded maxima reject the whole arrangement. Windows remain independently movable.

## Window commands

| Example | Effect |
|---|---|
| `move #12` | Reveal the window in place and move the camera to it |
| `place #12 -240 0` | Snap the lower left to the nearest grid point in [World coordinates](../concepts/world.md) |
| `resize #12 8` | Set width to eight cells. A single `50vh` changes only height |
| `resize #12 50vw 100vh` | Half width, full height, anchored top left. `px` means World pixels. `full` alone fills both axes |
| `maximize #12` / `fullscreen #12` | Toggle maximized / fullscreen. Leaving fullscreen preserves the previous maximized state |
| `minimize #12` / `restore #12` | Hide / restore into the current view. If visible, clear maximized and fullscreen states |
| `close #12` | Request an orderly close |
| `disconnect #12` / `kill #12` | Disconnect the Wayland client / disconnect and terminate the process |

**The last two actions run immediately on confirmation.** They can discard unsaved work on the same connection or process. Internal clients and shared Xwayland are exempt. `kill` rejects an unidentified process before disconnecting.

## Palette only

| Input | Scope |
|---|---|
| `settings` / `reload` | Open [Settings](../configuration/settings.md) / reload |
| `info #12` | Connection, dimensions, intersecting views and input owner |
| `info stats` / `info stats viewport:DP-1` | [Frame statistics](../development/performance.md) for the originating / named view |
| `priority #12 2` / `priority viewport -1` | Window / originating view. Use `viewport:DP-1` for a named view. Higher signed 32-bit values win |
| `blur 64px` / `blur #12 64px` | Global / behind one window. Integer 1–512 px, default 32. Opacity stays unchanged |
| `debug damage` | Toggle a damage overlay on the physical display |

`priority` with `auto` restores 1 for focused windows and 0 otherwise, or `sync_priority` for views. `0` pins zero. [Scheduling overrides](../configuration/displays.md) expire with their targets.

`blur off` suspends all blur and `on` resumes it. For a window, `on` uses the common radius, `off` disables that window and `auto` follows the application. Global `auto` resumes with the default radius. Overrides are session-local.
