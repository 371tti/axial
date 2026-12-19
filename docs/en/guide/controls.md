# Window controls

[日本語](../../jp/guide/controls.md) · [Getting started](../guide.md) · [Change shortcuts](settings.md#shortcuts)

By default, either **Super** key acts as **Mod**. Left-click a window to select it.

Each row shows the desktop before the action on the left and after it on the right. The **bright blue border** marks the focused window. The **light blue frame** shows the area you will see when you release Mod (the viewport).

[Move and resize](#move-and-resize) · [Focus](#focus) · [Swap](#swap) · [WMC](#wmc) · [Common shortcuts](#common-shortcuts)

## Move and resize

| Keys | What changes |
|---|---|
| Mod + arrow | Move the camera. Moving right makes the windows on screen slide left. |
| Mod + Ctrl + arrow | Carry A with you, keeping it in the same place on screen. |
| Mod + Alt + arrow | Expand A in the direction of the arrow. Keep holding Mod and press the opposite arrow to shrink it. |

![With the right arrow, the top row moves only the viewport, the middle row moves the viewport and A, and the bottom row extends the right edge of A.](../../assets/window-controls.svg)

**With a mouse**, replace the arrow keys with mouse movement. No button is needed. Hold Mod + Ctrl + Alt to move and resize at once.

<details>
<summary>Shrink, move and resize together, or use Shift to reach a boundary</summary>

If you expand right first, pressing left shrinks the window with the left edge fixed. Up and down work the same way. Release Mod to choose a new edge.

Movement and resizing snap to the grid. **Mod + Shift + →** moves the right edge of the viewport to the next right edge. **Mod + Alt + Shift + →** extends the window to the next boundary.

![Move the right edge back, carry and expand A with the mouse, align the viewport with the right edge of B, or extend A to the left edge of B.](../../assets/window-steps.svg)

</details>

Even when maximized or fullscreen, carry the window with **Mod + Ctrl + Arrow** or **Mod + Ctrl + mouse motion**. Leaving the mode restores its original size at the new location.

<details>
<summary>Click, drag the title bar or an edge, and maximize</summary>

If a title bar is visible, drag it to move just the window. Drag an edge to resize it. Maximizing fills the grid of the current viewport.

![Click B to focus it, drag the title bar of A to the right, drag its right edge to expand it, or maximize A.](../../assets/window-pointer.svg)

</details>

Hold **Mod** to zoom out around the center of the screen. Scroll to zoom around the pointer. Release Mod to return to 100% zoom inside the light blue frame.

<details>
<summary>Zoom and reset the camera</summary>

![Hold Mod to see the surrounding area, scroll to zoom out further, release Mod to return to 100%, or press Mod + 0 to return to the origin.](../../assets/window-view.svg)

</details>

## Focus

Press **Mod + Ctrl + Alt + arrow** to select a window in that direction. In the first two rows, B stays in place. If B fits on screen, only the focus border moves. Otherwise, the camera moves just enough to show all of B.

Changing focus by clicking a window or selecting it from the taskbar moves the camera the same way.

In the last two rows, C completely covers B. Add **Shift** to skip B and select C instead.

![Focus right to select B in view, bring all of B into view, raise B from behind C, or use Shift to select C.](../../assets/window-focus.svg)

## Swap

Press **Mod + Ctrl + Shift + arrow** to swap A with the adjacent area. Focus stays on A.

1. A and B can swap even if their widths differ, as long as their heights match and their edges line up.
2. If B and C form a rectangle against the side of A, they swap as a pair. D stays in place.
3. If A overlaps B or a swap is otherwise impossible, only A moves to the end of the row.

![Swap right to exchange A with B, swap A with the stacked pair B and C, or move an overlapping A to the right of D.](../../assets/window-swap.svg)

## WMC

To find a window by name, press **Mod + M** to open the command bar. Type part of the name and press **Tab** to select a match. Press **Enter** to apply the preview or **Esc** to cancel.

| Keys | What moves |
|---|---|
| Mod + M (`move`) | The camera moves only as far as needed to show the whole window. |
| Mod + C (`call`) | The window comes to your current viewport. A single window fills its grid. |
| Ctrl + / | Open an empty command bar. |

In the diagram, A is `#12` and B is `#24`. To **place Firefox and Alacritty side by side**, open both and press **Mod + C** → `fire` → **Tab** → `|` → `alac` → **Tab** → **Enter**. Replace `|` with `/` to place the first window below the second.

Each window gets at least about 30% of the viewport width. If the row does not fit, it extends to the right.

![Move the camera to B, call B to the current viewport, or arrange A and B side by side or vertically.](../../assets/window-wmc.svg)

<details>
<summary>Set a position or size</summary>

Press **Ctrl + /** to enter a command. Replace `#12` with your window ID or type the app name and press **Tab**.

| Command | Result |
|---|---|
| `resize #12 8` | Set the width to eight cells and keep the current height. |
| `resize #12 50vw 100vh` | Use half the viewport width and its full height. |
| `resize #12 full` | Fill the viewport grid. |
| `place #12 -240 0` | Move the bottom-left corner to the grid point nearest (−240, 0). |
| `maximize #12` / `fullscreen #12` | Toggle maximization / fullscreen |
| `minimize #12` / `restore #12` | Hide / show. On a visible window, `restore` returns to normal size |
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
| Mod + H / Mod + Tab | Minimize / restore the most recently minimized window first |
| Mod + F / Mod + Shift + F | Toggle maximization / fullscreen |
| Mod + Q | Request a normal close. Hold to force quit |
| Mod + 0 | Reset the camera to the origin |
| PrintScreen | [Save the current viewport as a PNG](sharing.md#screenshots) (requires grim) |
| Ctrl + Alt + F1–F12 | Switch virtual terminals from the physical keyboard |
| Ctrl + Alt + Esc | End the Axial session. In the remote desktop client, return to your local desktop and stay connected. |

If an application stops responding, hold **Mod + Q**. Keep holding for **5 more seconds** after the warning to run `kill`. Releasing the shortcut or changing focus cancels the operation. If the notification service does not accept the warning, Axial cancels the force quit.

<details>
<summary>Open, minimize, restore and close a terminal</summary>

![Open terminal A, minimize it to focus B, restore A, then close it. Mod + Tab cannot restore a closed window.](../../assets/window-actions.svg)

</details>

<details>
<summary>Take a screenshot, switch terminals or leave the session</summary>

![Save the viewport as a PNG, switch from TTY 3 to TTY 4, end Axial, or minimize the remote desktop client.](../../assets/window-session.svg)

</details>
