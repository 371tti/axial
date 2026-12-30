# WMC syntax

[Contents](../index.md)

Commands target the seat and viewport that opened the [palette](../controls/wmc.md). Enter one command per line in lowercase. Substitute actual window IDs for `#12` and similar examples. If another seat's input blocks control, release held keys or buttons on that seat before retrying.

## Find a target

Combine filters with spaces to require all conditions, as in `app:chromium title:"API Guide"`. Completion replaces the query with a reference such as `Chromium#12`. Execution requires the trailing `#12`. Quote names containing spaces or special characters, as in `"My App"#12`.

| Search | Matches |
|---|---|
| No prefix | Display name, app ID, title and executable name |
| `name:` / `app:` / `title:` | Display name / app ID / title |
| `proc:` / `pid:` / `#` | Executable name / process ID / window ID |
| `tag:` / `type:` | App tag / `dialog` (modal child) or `normal` |

Text matches ignore case and rank exact matches first, then prefixes, substrings and characters in order (e.g. `crm` for Chromium). IDs allow exact and prefix matches only. Ties favor recently focused windows on this seat. Windows already used elsewhere in the layout are excluded.

## Layout expressions

`call` keeps the camera still, restores selected windows to normal, raises them in written order and focuses the last. You can move each independently afterward.

![Move, call and horizontal or vertical splits](../../assets/window-wmc.svg)

```text
call #12
call #12 | #24
call #12 | (#24 / #37):6
call _ | (#12 + #24)
```

- A single window fills the 1× grid. `|` splits left to right, `/` bottom to top and `+` stacks windows in the same area. Group mixed operators with parentheses. `_` leaves a gap of at least 1×1 cells.
- `:number` fixes columns in a horizontal split or rows in a vertical split. Line 3 places `#24` below `#37` in the rightmost six columns. Flexible spans split space evenly subject to minima, with extra cells going to earlier entries. If all spans are fixed, leftover space stays on the right or top.
- Each window needs the greater of the application's minimum width and 30% of all columns rounded to the nearest cell. Even in nested groups this means at least 5 of 16 columns or 10 of 32. On a 32-column grid replace `:6` above with `:10` or more, or omit it.

Minimum dimensions can extend a layout to the right or up. Repeated IDs, undersized fixed spans, exceeded maxima or more than 256 levels of nesting reject the whole layout.

## Window commands

| Example | Effect |
|---|---|
| `move #12` | Reveal the window in place and move the camera just enough to show the focus target. A modal child takes precedence. |
| `place #12 -240 0` | Snap the lower left to the grid point nearest the integer [World coordinates](../concepts/world.md). Preserve maximized or fullscreen state. |
| `resize #12 50vw 100vh` | Return to normal and change width and height from the top left. |
| `maximize #12` | Toggle maximization. From fullscreen, switch to maximized. |
| `fullscreen #12` | Toggle fullscreen. Leaving it restores the previous maximized state. |
| `minimize #12` / `restore #12` | Hide or restore in the current view with state preserved. On a visible window `restore` clears maximization and fullscreen. |
| `close #12` | Ask the app to close the window. |
| `disconnect #12` / `kill #12` | Disconnect the Wayland client. `kill` also sends SIGKILL to the process. |

`resize` takes nonnegative integers. Bare numbers count cells, `px` means World pixels and `vw` / `vh` are percentages of the viewport width / height at 1×. Two values specify width then height. A single value changes width, except `vh` values such as `50vh` change height and `full` fills both axes. Width `100vw`, height `100vh` and `full` on either axis align both edges to that grid span. `place` and `resize` keep the camera still and round dimensions to the grid. Each axis requires at least one cell and the app's minimum. Exceeding a maximum fails.

**`disconnect` and `kill` run immediately on confirmation.** You may lose unsaved work on the same connection or process. Internal clients and shared Xwayland are excluded. `kill` rejects an unidentified process before disconnection.

## Palette only

These commands are unavailable through `wmc` in [Control](../api/control.md) or [MCP](../api/mcp.md). `viewport` means the originating view. `viewport:DP-1` identifies a view by name.

| Example | Effect |
|---|---|
| `info #12` | Show protocol, PID, dimensions, intersecting views, focusing seats and input owner without moving the window. |
| `info stats` / `info stats viewport:DP-1` | Update [frame statistics](../development/performance.md) about once per second for the originating or named view. |
| `settings` / `reload` | Open [Settings](../configuration/settings.md) or reload the configuration. |
| `debug damage` | Toggle a redraw overlay on the originating physical display. |
| `priority #12 2` / `priority viewport -1` | Pin [scheduling priority](../configuration/displays.md) for a window or view. Higher signed 32-bit values win. |
| `blur 64px` / `blur #12 64px` | Set global blur radius or the radius behind one window. Use integers 1–512 px, optionally omitting `px`. Opacity stays unchanged. |

`priority` with `auto` restores defaults. Windows use 1 when focused and 0 otherwise. Views use `sync_priority`. A value of `0` pins zero.

`blur off` suspends all blur including overrides. `blur on` resumes it and `blur auto` resumes with the default 32 px. For individual windows `on` uses the common radius, `off` disables blur and `auto` follows the app. Priority and blur overrides expire with their targets and are never saved to configuration.
