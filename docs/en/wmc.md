# Window Management Command (WMC)

[日本語](../jp/wmc.md)

[Architecture index](architecture.md) · [World and Window Management](wm.md) · [Current user guide](guide/controls.md#wmc)

## Startup and Configuration

Fix the Seat that launched WMC and the Viewport assigned to it at that time as the operation target. Apply the same rules to physical displays and remote virtual displays. Axial launches the adjacent `axial-ui` executable as a separate process and passes it a dedicated Wayland connection. Display the UI in the target output's Overlay Layer with `KeyboardInteractivity::Exclusive`. Do not register the preview in World. On exit, remove the layer by disconnecting the Wayland connection.

By default, configuration files are in `~/.config/axial/`.

- `shortcuts` in `config.yaml` specifies the launch keys accepted by Axial and the initial input string for each key.
- `wmc.yaml` configures input-field key bindings, fonts and colors, search and completion, history, and preview. Read it each time WMC starts so changes take effect without restarting Axial.

All launch keys open the same command input field. By default, Mod + M opens it with `"move "`, Mod + C with `"call "`, and Mod + / with an empty field. Preserve the trailing space and place the cursor at the end.

The entire command, including its name, can be edited. Completion, preview, and execution are always determined from the current input. For example, even if opened with Mod + M, changing `move` to `call` switches to a call operation. The initial input alone does not execute anything.

## Session commands

`info <target>` displays a snapshot in the palette without moving, restoring or focusing the window. Apply refreshes the details and Cancel returns to the prompt. Closing the target dismisses its details.

- **Protocol** identifies Wayland or Xwayland. For Xwayland, window and surface totals cover the same Xwayland server.
- **Viewports** lists the cameras whose bounds at the target zoom overlap the window, regardless of occlusion. Minimized windows and locked physical outputs are excluded.
- **Focused by** lists the Seats that retain this window as their focus behind the panel. **Input owner** identifies the Seat handling shared input for this Wayland connection. If only one input type is shared, the label specifies keyboard, pointer or text input. **Seat policy** shows whether automatic detection or a [per-app override](guide/settings.md#single-seat-apps) applied when the client connected.
- The connecting process supplies the PID and executable identity. Window and Surface counts cover the Wayland connection. Buffer size refers to the target's root Surface. Core returns these details only on request over the private pipe.

`info stats` and `info stats viewport` show [rendering statistics](frames.md#per-viewport-rendering-metrics) for the Viewport that opened the panel. `info stats viewport:<name>` selects a named Viewport. Apply reports the interval since the last sample. Editing, cancelling, closing the panel, removing the target or disconnecting its display stops updates. Locking the session also ends subscriptions to physical displays from independent Seats. Updates leave layout revisions and command history unchanged. `info stats#12` still selects a Window.

`settings` and the terminal command `axial info` share one regular window per Wayland display. `settings` restores the existing editor and keeps the current page. Close the window before switching configuration files.

`blur [<target>] on|off|auto|<radius>` controls [background blur](guide/controls.md#wmc) across all Viewports for the current session. The radius is an integer from 1 to 512 output pixels. Both `6px` and `6` set the same radius.

- Without a target, the radius applies to regions requested by apps and panels. `off` pauses all blur, including overrides. `on` resumes at the previous radius. A number resumes at that radius and `auto` resumes at the default of 32 px. Both preserve window overrides.
- With a target, `on` uses the session radius and a number sets a separate radius. Axial blurs the entire backdrop once, following the rounded window frame. `off` disables blur for that window. `auto` removes the override and restores the latest region committed by the app. Closing the window clears its override.

`debug damage` toggles the [damage overlay](guide/testing.md#comparing-performance) on the physical Viewport where the panel opened. It starts off and does not persist across sessions.

`reload` requests a live configuration reload. Both `settings` and `reload` take no arguments. Core checks panel ownership before executing any WMC session command. The external `wmc` control interface rejects all session commands.

<a id="panel"></a>
## Expanding panel

Click a command to start filling in its arguments. For example, selecting `move` opens the window list. A click only completes the input. Beside the field, show the current completion or execution key and the cancel key from `wmc.yaml`.

`axial-ui` uses [AntiWebUI](https://github.com/bea4dev/AntiWebUI)’s Wayland backend and Material 3 Expressive. It reads DMA-BUF feedback on the dedicated connection to render on the compositor’s GPU. Search, completion and layout planning live in `axial-management::command`. Core handles execution and per-Seat history.

Run `cargo run -p axial-ui --example panel` to try the same panel in a sample World. The buttons below it switch between the command list, search, split and nested examples. Enter does not run commands in this standalone preview.

Use one dedicated Wayland connection and one Overlay per launch. Select the target output explicitly. [Owner Seat routing](wayland.md#connections-using-one-seat-for-input) accepts typing without a click. Keep Seat selection out of the UI. Open at most one panel per Seat. On cancellation restore valid focus on the launching Seat. After execution respect the focus chosen by the command.

| Input state | Presentation |
|---|---|
| Empty | Show all command names and descriptions below the field, up to six rows at a time. |
| Nonempty | Show up to six matches below the field, keeping the selected row visible. Identify windows by name, title and ID even without an icon. Apply the same rules to the initial `move ` and `call ` strings. |
| Valid plan | Show the placement preview to the right of the matches, or on its own when there are none. Discard stale plans on input or revision changes. Give a brief reason for invalid input. |

- Keep the same field, caret, selection and IME composition through expansion and collapse. Enter during composition must not execute a command. `completion: false` hides suggestions and `preview: false` hides the diagram. Always validate before applying.
- Center horizontally with a fixed top edge and expand downward. Keep a stable width that fits the output and let content determine height. On narrow outputs stack the preview below the matches and reduce visible rows as needed. Leave input outside the panel unobstructed.
- Resize once to the expanded height and animate clipping and opacity inside the panel. Shrink after the transition. Follow the latest input without resizing the Surface every frame. Avoid unnecessary redraws at rest.
- Map background, text, accent and selection colors to M3 roles using the precedence below. Honor the font in `wmc.yaml` and use bundled UDEV Gothic NFLG when unspecified. Keep the existing theme files.

## Colors

Settings and Info use the current draft and subscribe to [desktop colors](guide/settings.md#follow-the-shell-colors) through the XDG Settings portal in `theme: relative` mode. Settings and WMC share the same contrast adjustment for backgrounds and accents. These adjustments affect only the UI. Swatches and preview borders use the original colors.

Axial sends the fixed or desktop palette over the existing WMC channel at launch and on changes. Color changes alone leave the placement preview revision unchanged. Resolve each color from the individual override in `wmc.yaml`, then `palette_file`, the Axial palette, and finally the default. Report an unreadable explicit `palette_file` or invalid colors as a configuration error. WMC needs no file watcher or Shell-specific IPC.

Axial uses the same precedence in the default `wmc.yaml` for the font for name tabs and cursor tags and the accent that determines viewport colors. Configuration reloads and desktop palette changes also update existing outlines, tabs, seat tags and colored cursors.

## WMC Input

All bindings below can be changed in `wmc.yaml`. Highlighting a suggestion with the arrow keys preserves the draft.

| Default key | Action |
|---|---|
| ↑ / ↓ | Highlight a suggestion. Browse history when pressing ↑ on an empty prompt, browsing history already or seeing no suggestions |
| Ctrl + P / Ctrl + N | Always recall older / newer commands. Moving past the newest restores the draft |
| Tab / Shift + Tab | Apply next / previous completion candidate |
| Enter | Insert the highlighted suggestion like Tab. Otherwise apply the preview or refresh the displayed window details |
| Esc | Clear the highlight, return from details to the prompt or close the prompt without applying |
| Ctrl + A | Select all |
| Ctrl + C / X / V | Copy / cut / paste |
| Ctrl + Z / Y | Undo / redo input editing |
| Ctrl + ← / → | Move by word |
| Shift + ← / → | Extend selection |
| Home / End | Move to start / end of line |

Repeated completion cycles through candidates for the original search string. Each time, replace only the completion target in the input field and update the placement preview. Loading history or completing text does not change placement. Execution requires a valid preview corresponding to the current input.

## WMC Search and Completion

Complete the first word by prefix from `call`, `move`, `place`, `resize`, `maximize`, `fullscreen`, `minimize`, `restore`, `close`, `disconnect`, `kill`, `info`, `blur`, `debug`, `settings` and `reload`. An empty line offers all commands. Keep the list in place while the selection is visible. Scroll just enough to reveal the selected row when it crosses either edge. For commands that take arguments, insert a space after the command and preserve existing arguments. After a unique match, the next Tab completes at the new cursor position.

Typing `(` or `"` inserts the matching delimiter and places the cursor inside. Wrap selected text if present. Typing the closing delimiter just before it moves past it. Backspace inside an empty pair removes both characters. Leave parentheses inside quotes and pasted text unchanged. Set `completion: false` in `wmc.yaml` to disable suggestions and automatic pairing.

Normal input searches across application name, title, and executable name. Matching is case-insensitive and prioritized as exact, prefix, then substring. On ties, prefer the Window most recently focused by the operating Seat.

- Complete both field names and values. Supported fields are `name:` (display name), `app:` (App ID), `title:`, `proc:` (executable name), `pid:`, `tag:`, `type:` (kind), and `#` (Window ID). Filter to entries matching every space-separated condition. Quote values containing spaces.
- For example, `pi` can complete to `pid:`. At `pid:`, show actual PIDs of candidate Windows. At `pid:12`, show candidates whose PIDs have that numeric prefix, such as `pid:1234`. For PID and Window ID, show exact matches first. Show Windows sharing a PID separately, distinguished by title and Window ID.
- Show the matching value alongside its Window reference. For example, completing `pid:1234 → Firefox#42` inserts `Firefox#42` into the input field. Quote names containing spaces or reserved characters, as in `"foo_bar"#42`. Use Window ID for identification at execution time.
- Exclude Window IDs already referenced elsewhere in the placement expression from candidates. Do not exclude the reference currently being edited. A Window whose reference was removed becomes selectable again.

## WMC History

Axial keeps session history in memory per Seat. History remains when WMC closes. The default limit is 100 entries and can be changed in `wmc.yaml`.

- Record commands successfully applied in one operation and their resolved `WindowId` references. Re-running the same command moves its existing entry to the newest position. Remove the oldest entry when the limit is exceeded.
- When a Window is destroyed, remove from every Seat any history entry containing its ID. Do not remove entries when a Window is minimized or temporarily hidden.
- Save the current input when history navigation begins. Moving past the newest entry restores that saved input.

## WMC Placement and Execution

- `move` follows the [focus visibility rule](wm.md#directional-focus), moving the camera only as far as needed to reveal the target. Preserve the target Rect, unminimize it, and raise it.
- `place <target> x y` positions the lower-left corner at the grid point nearest the signed World pixel coordinates. Keep the camera still and snap the current size using the same constraints as `resize`.
- `maximize <target>` toggles maximization and switches fullscreen to maximized. `fullscreen <target>` toggles fullscreen, preserving any prior maximization on exit. Both show a minimized target.
- `minimize <target>` hides the window. `restore <target>` places a minimized window in the current Viewport using [launch placement](guide/settings.md#placement-on-launch-and-restore) with its state intact, or clears both maximization and fullscreen on a visible window. `close <target>` requests that the application close the window. Minimize and close preview the current target rectangle.
- `disconnect <target>` closes the target's Wayland connection. `kill <target>` disconnects it and sends SIGKILL to the connecting process. Each command takes one window, has no effect during preview and runs immediately on confirmation. All windows sharing that connection or process may be affected.
- Both commands exclude internal connections and the shared Xwayland server managed by Axial. If the peer cannot be identified by a pidfd obtained on connection, reject `kill` before disconnecting.
- `resize <target> w [h]` restores, raises and focuses a window such as `Firefox#12` or `#12` without moving the camera. Snap its position and dimensions to the nearest grid lines using the top-left corner as the anchor.
  - Nonnegative integers count grid cells. Use `px` for World pixels and `vw` / `vh` for percentages of the Viewport width / height at 1:1 scale. Round once after conversion, respecting a minimum of one cell and the client minimum on each axis. Reject sizes above the client maximum.
  - A single dimension changes only the width, except that `vh` alone changes only the height and `full` alone changes both. A width of `100vw`, a height of `100vh`, or `full` on either axis aligns that axis to both edges of the Viewport's central grid area.
- `call` keeps the camera fixed and places only the targets in the current Viewport. A single target uses the entire grid area. Unmaximize, exit fullscreen, and unminimize the targets. Stack them to the front in written order and focus the last target. Do not swap with unrelated Windows.
- `call` placement uses the [central grid area](wm.md#viewport-central-grid-area) at 1:1 scale. Each Window gets at least 30% of the destination grid width rounded to the nearest column, or its application minimum if larger. Nested groups use the same basis. Reject fixed widths below this minimum. The minimum size of an empty cell is 1×1 grid cell. On a specified axis, leave cells left over after sizing all elements at the right or top within the area. Extend to the right or top when minimum sizes exceed the area, and reject violations of maximum sizes.
- Resolve references using [`WindowId`](wm.md#window). Choose a display name in this order: app ID suffix, title, executable name. Obtain PID from Wayland connection credentials and, when available, executable name from `/proc`. Tags use xdg-toplevel-tag. `dialog` type denotes a modal child.

## Preview and Commit Consistency

The UI communicates over inherited private pipes using one JSON object per line. Core binds the session to the Seat and Viewport at launch. When placement state changes, Core advances the revision and sends the stacking order, parent relationships, Viewport and Grid. The UI previews the command and submits its text, the displayed revision and the history limit.

For window commands, Core rejects a stale preview, sends the new state and reason, and waits for confirmation. The local panel commands `info`, `blur`, `settings`, `reload` and `debug damage` use the latest state of the invoking Seat even if another Seat has just changed the layout. The UI and Core use the same placement calculation. MCP commands use the same execution path. The WM applies the entire batch after checking targets, duplicates, coordinate range, grid and size constraints. Configure replies arrive asynchronously. History records the actual targets.

When activating a parent window, check whether its modal dialog can receive input. If another Seat is holding a key or otherwise prevents handoff, reject the move or restore before changing geometry or stacking order. This also applies when maximizing a minimized window or making it fullscreen.

Placement uses [World coordinates and Rect](wm.md#world-and-rect). Empty space has no ID. For camera moves, `destination` is the resulting Rect with unchanged dimensions. When a modal child takes focus, `move` reveals that child. No layout tree is retained.
