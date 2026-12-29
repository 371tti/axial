# Window controls

[日本語](../../jp/guide/controls.md) · [Getting started](../guide.md) · [Change shortcuts](settings.md#shortcuts)

By default, either **Super** key acts as **Mod**. Left-click a window to select it. You can move, resize and close it from the keyboard even without a title bar.

The [47-second walkthrough](../../assets/axial-controls.mp4) shows the keys in the lower right as you open a terminal, move it, resize it, minimize it and bring it back. The [18-second demo](../../assets/axial-demo.gif) covers Swap, zoom, and the WMC commands `move` and `call`.

Each row shows the desktop before the action on the left and after it on the right. The **bright blue border** marks the focused window. The **light blue frame** shows the area you will see when you release Mod (the viewport).

[Move and resize](#move-and-resize) · [Focus](#focus) · [Swap](#swap) · [WMC](#wmc) · [Common shortcuts](#common-shortcuts)

## Move and resize

### Arrow key reference

Hold the keys in the left column and press **← ↑ ↓ →**. Hold the arrow to repeat. A is the focused window in the diagrams.

| Modifiers | Action |
|---|---|
| Mod | Move the camera one cell. Moving right makes windows slide left on screen. |
| Mod + Shift | Move the camera to the next boundary. |
| Mod + Ctrl | Move the camera and A one cell, keeping A in the same spot on screen. |
| Mod + Ctrl + Shift | Move to the next region, [swap](#swap) on contact or align corners. |
| Mod + Alt | Resize A one cell at a time. |
| Mod + Alt + Shift | Resize A to the next boundary. |
| Mod + Ctrl + Alt | [Focus](#focus) a window in that direction. |
| Mod + Ctrl + Alt + Shift | Move focus past completely hidden windows. |

![With the right arrow, the top row moves only the viewport, the middle row moves the viewport and A, and the bottom row extends the right edge of A.](../../assets/window-controls.svg)

### Mouse controls

Move the mouse without pressing a button. The pointer stays in the same spot on screen.

| Hold while moving the mouse | Action |
|---|---|
| Mod | Move the camera. |
| Mod + Ctrl | Carry A with the camera. |
| Mod + Alt | Resize A in grid steps with the same animation as the arrow keys. |
| Mod + Ctrl + Alt | Carry and resize A at the same time. |

Scroll to zoom in any of these modes. With **Mod + Ctrl + Alt**, arrow keys move focus while mouse motion carries and resizes the window.

<details>
<summary>Shrink, move and resize together, or use Shift to reach a boundary</summary>

The first edge you expand on each axis stays active. Expand right, then press left to shrink the window with the left edge fixed. If you hold both arrows, the most recently pressed one wins. Release Mod to choose a different edge. The usual minimum is one cell in each direction. Application size limits also apply.

Window and viewport edges act as boundaries. **Mod + Shift + →** aligns the viewport’s right edge with the next right edge. **Mod + Alt + Shift + →** moves the active edge to the next boundary on the right. Both operations snap to the grid and stop if there is no candidate.

![Move the right edge back, carry and expand A with the mouse, align the viewport with the right edge of B, or extend A to the left edge of B.](../../assets/window-steps.svg)

</details>

Even when maximized or fullscreen, carry the window with **Mod + Ctrl + Arrow** or **Mod + Ctrl + mouse motion**. Restoring it to normal returns it to its original size at the new location. Restore it before resizing an edge.

<details>
<summary>Click, drag the title bar or an edge, and maximize</summary>

If a title bar is visible, drag it to move just the window. Drag an edge to resize it. Maximizing fills the grid of the current viewport.

![Click B to focus it, drag the title bar of A to the right, drag its right edge to expand it, or maximize A.](../../assets/window-pointer.svg)

</details>

Hold **Mod** to zoom out slightly. Scroll or press **Mod + PageUp** to zoom in and **Mod + PageDown** to zoom out. Hold either key to repeat. All zooming keeps the center of the screen fixed. The light blue frame stays centered as you pan. Release Mod to return to 100% zoom inside the frame at your destination.

<details>
<summary>Zoom and reset the camera</summary>

![Hold Mod to see the surrounding area, scroll to zoom out further, release Mod to return to 100%, or press Mod + 0 to return to the origin.](../../assets/window-view.svg)

</details>

## Focus

Press **Mod + Ctrl + Alt + arrow** to select a window in that direction. In the first two rows, B stays in place. If B fits on screen, only the focus border moves. Otherwise, the camera moves just enough to show all of B.

Clicking a window, selecting it from the taskbar and using WMC `move` all move the camera only as far as necessary. When a window is larger than the viewport, directional focus prioritizes the edge in the direction of travel.

In the last two rows, C completely covers B. Add **Shift** to skip B and select C instead.

![Focus right to select B in view, bring all of B into view, raise B from behind C, or use Shift to select C.](../../assets/window-focus.svg)

## Swap

Use **Mod + Ctrl + Shift + arrow** to approach a neighbor or trade places with it. With A focused, press Right to do the following.

1. **Overlap** — Only A moves. It stops at the first free space to the right that fits the entire window.
2. **Gap ahead** — A stops just before the nearest window B. Press again to try a swap.
3. **Shared edge** — A swaps with a neighboring region of matching height. B and C can form that region together. If the edges do not line up, A stays put.
4. **Nothing ahead** — A aligns its right edge with that of a window touching it above or below. Press again so only the corners touch. From the last position in the diagram, press Left to return above B or Down to move alongside B on the right.

The same rules apply in every direction. Focus stays on A. The camera stays put if A still fits on screen. Minimized, maximized and fullscreen windows do not participate.

![Moving right to close a gap, swap with one window or two, align right edges and touch at one corner.](../../assets/window-swap.svg)

## WMC

Press **Mod + /** to open the command palette. Commands and descriptions appear before you type. Search for a window by part of its app name or title.

![The command palette with call selected](../../assets/screenshots/command-palette.png)

| Keys | Action |
|---|---|
| **Mod + M** (`move`) | Move the camera just enough to show the whole window |
| **Mod + C** (`call`) | Bring windows to the current viewport. One window fills the grid |
| **Tab** / **Shift + Tab** | Select the next or previous match. You can also click a suggestion |
| **↑** / **↓** | Highlight a suggestion. **Enter** or **Tab** inserts it. **Esc** clears the highlight. **↑** on an empty prompt opens history |
| **Ctrl + P** / **Ctrl + N** | Browse older or newer commands even while typing. Advance past the latest entry to restore your draft |
| **Enter** / **Esc** | Apply the preview or cancel |

**Place Settings and a terminal side by side**

1. Open Axial Settings and Alacritty, then press **Mod + C**.
2. Type `axial` and press **Tab** to select Settings. Type `|`, then `ala` and press **Tab** to select the terminal. If several windows match, cycle through them with **Tab**.
3. Check the layout and press **Enter**. Each box shows its width and height in grid cells.

![A call preview with Axial Settings on the left and Alacritty on the right](../../assets/screenshots/layout-preview.png)

Replace `|` with `/` to place the first window below the second. Each window in a row gets at least about 30% of the viewport width. If the row does not fit, it extends to the right.

![Move the camera to B, call B to the current viewport, or arrange A and B side by side or vertically.](../../assets/window-wmc.svg)

**Inspect a window**

Press **Mod + /**, choose `info`, select a window and press **Enter**. If you know its ID, enter `info #1` directly. The palette shows the protocol (Wayland or Xwayland), position, size, overlapping Viewports, focused Seats, input owner, PID and executable. **Enter** refreshes the details. **Esc** returns to the prompt.

**View rendering statistics**

Press **Mod + /**, enter `info stats` and press **Enter**. The panel shows composition FPS, redraw percentage, GPU time and submission counts for its Viewport about once a second. No startup flags are required. To inspect another Viewport, type `info stats viewport:` and press **Tab** to choose a name. **Enter** ends the current sample immediately. **Esc** stops updates and returns to the prompt.

Drawing the panel itself contributes to the totals on its Viewport. To check idle behavior, inspect it from another Viewport. [Read the metrics](../frames.md#per-viewport-rendering-metrics).

Run `settings` to open [Settings](settings.md#settings-window) or `reload` to reload the session configuration.

**Blur the background**

Press **Mod + /**, enter a command and press **Enter**. The radius ranges from 1 to 512 screen pixels and defaults to 32 px. You can omit the `px` suffix. A larger radius obscures more background detail. Text and borders in the foreground stay sharp.

| Command | Effect |
|---|---|
| `blur 64px` | Use a 64 px radius for regions requested by apps and panels |
| `blur off` / `blur on` | Pause or resume all blur, including window overrides |
| `blur auto` | Resume at the default session radius of 32 px |
| `blur #12 on` / `blur #12 128px` | Blur the entire backdrop of window #12 at the session radius or at 128 px |
| `blur #12 off` / `blur #12 auto` | Disable blur for #12 or restore the app’s request |

Blur shows through translucent areas. Window opacity stays the same. These settings last for the current session.

<details>
<summary>Set a position, size or window state, or close an application</summary>

Press **Mod + /**, click `resize`, choose a window and type `50vw 100vh` to preview a half-width, full-height window.

Replace `#12` with the window ID. To distinguish windows of the same app, type `title:` or `pid:` and press **Tab**. See [search and completion](../wmc.md#wmc-search-and-completion).

| Command | Result |
|---|---|
| `resize #12 8` | Set the width to eight cells and keep the current height. |
| `resize #12 50vw 100vh` | Use half the viewport width and its full height. |
| `resize #12 full` | Fill the viewport grid. |
| `place #12 -240 0` | Move the bottom-left corner to the grid point nearest (−240, 0). |
| `maximize #12` / `fullscreen #12` | Toggle maximization / fullscreen |
| `minimize #12` / `restore #12` | Hide / restore here. On a visible window, `restore` returns to normal size |
| `close #12` | Ask the application to close the window |
| `disconnect #12` | Close the target's Wayland connection |
| `kill #12` | Disconnect the target and forcibly terminate its process |

**Warning** Both `disconnect` and `kill` run immediately on confirmation. Other windows sharing the connection or process may close and you may lose unsaved work.

![With the camera fixed, change the width of A, use half the width and full height, fill the viewport, or change only the position.](../../assets/window-size.svg)

</details>

## Common shortcuts

| Keys | Action |
|---|---|
| Mod + Enter / Home + Enter | Open Alacritty / the configured terminal (Konsole by default) |
| Mod + F6 | Switch a [shared keyboard](settings.md#physical-input-seats) to its next seat. |
| Mod + H / Mod + Tab | Minimize / restore the last minimized window to the current viewport. All Seats share this order. |
| Mod + F | Resize to fill the Viewport grid. You can swap or resize immediately afterward. |
| Mod + Q | Request a normal close. Hold to force quit |
| Mod + PageUp / PageDown | Zoom in / out around the screen center |
| Mod + 0 | Reset the camera to the origin |
| PrintScreen | [Save the current viewport as a PNG](sharing.md#screenshots) (requires grim) |
| Ctrl + Alt + F1–F12 | Switch virtual terminals from the physical keyboard |
| Ctrl + Alt + Esc | End the Axial session. In the remote desktop client, return to your local desktop and stay connected. |

**Force quit an unresponsive application.** Hold Mod + Q for **5 more seconds** after the warning to disconnect the client and terminate its process. Other windows of the same application may close. Release the shortcut, press another key or change focus to cancel. Axial also cancels if the notification service does not accept the warning.

[Change the force-quit shortcut](settings.md#shortcuts) · [Expand DMS notifications](settings.md#dms-notifications) · [Troubleshoot logout](workarounds.md#logout)

<details>
<summary>Open, minimize, restore and close a terminal</summary>

By default, a new terminal A opens at half the viewport width and full height. You can [change the initial size](settings.md#initial-window-size).

![Open terminal A, minimize it to focus B, restore A, then close it. Mod + Tab cannot restore a closed window.](../../assets/window-actions.svg)

</details>

<details>
<summary>Take a screenshot, switch terminals or leave the session</summary>

![Save the viewport as a PNG, switch from TTY 3 to TTY 4, end Axial, or minimize the remote desktop client.](../../assets/window-session.svg)

</details>
