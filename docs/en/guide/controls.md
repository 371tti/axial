# Window controls

[日本語](../../jp/guide/controls.md) · [Getting started](../guide.md) · [Change shortcuts](settings.md#shortcuts)

By default, either **Super** key acts as **Mod**. Left-click a window to select it.

## Move and resize

Each row shows the desktop before and after a shortcut. The light blue frame marks the viewport. The brighter blue border marks the focused window **A**. **B** stays in place.

![With the right arrow, the top row moves only the viewport, the middle row moves the viewport and A, and the bottom row extends the right edge of A.](../../assets/window-controls.svg)

| Keys | What changes |
|---|---|
| Mod + arrow | Move the camera. Moving right makes the windows on screen slide left. |
| Mod + Ctrl + arrow | Carry A with you, keeping it in the same place on screen. |
| Mod + Alt + arrow | Resize A. If you expand left first, keep holding Mod and press right to shrink it with the right edge fixed. Up and down work the same way. |

**With a mouse**, replace the arrow keys with mouse movement. No button is needed. Hold Mod + Ctrl + Alt to move and resize at once. Movement and resizing snap to the grid.

Holding Mod zooms out around the center of the screen. Scroll to zoom around the pointer. Release Mod to return to 100% zoom inside the light blue frame.

## Common shortcuts

| Keys | Action |
|---|---|
| Mod + Enter / Home + Enter | Open Alacritty / the configured terminal (Konsole by default) |
| Mod + Q | Close the selected window |
| Mod + H / Mod + Tab | Minimize / restore |
| Mod + 0 | Reset the camera position and zoom |
| Mod + Ctrl + Alt + arrow | Select a window in that direction. The camera stays put if the whole window is visible. |
| PrintScreen | [Save the current viewport as a PNG](sharing.md#screenshots) (requires grim) |
| Ctrl + Alt + F1–F12 | Switch virtual terminals from the physical keyboard |
| Ctrl + Alt + Esc | End the Axial session. In the remote desktop client, return to your local desktop. |

## WMC

To find a window by name, press **Mod + M** to open the command bar. Type part of the name and press **Tab** to select a match. Press **Enter** to apply the preview or **Esc** to cancel.

| Keys | What moves |
|---|---|
| Mod + M (`move`) | The camera moves to the window. |
| Mod + C (`call`) | The window comes to your current viewport. A single window fills its grid. |
| Ctrl + / | Open an empty command bar. |

To **place Firefox and Alacritty side by side**, open both and press **Mod + C** → `fire` → **Tab** → `|` → `alac` → **Tab** → **Enter**. Replace `|` with `/` to stack them vertically.

<details>
<summary>Set a position or size</summary>

Press **Ctrl + /** to enter a command. Replace `#12` with your window ID or type the app name and press **Tab**.

| Command | Result |
|---|---|
| `resize #12 8` | Set the width to eight cells and keep the current height. |
| `resize #12 50vw 100vh` | Use half the viewport width and its full height. |
| `resize #12 full` | Fill the viewport grid. |
| `place #12 -240 0` | Move the bottom-left corner to the grid point nearest (−240, 0). |

</details>

## Swap

Press **Mod + Ctrl + Shift + →** to swap A with the area on its right. If B and C together form a rectangle, they move as a pair.

```text
┌─────┬───┬───┐       ┌───┬─────┬───┐
│     │ B │   │       │ B │     │   │
│  A  ├───┤ D │   →   ├───┤  A  │ D │
│     │ C │   │       │ C │     │   │
└─────┴───┴───┘       └───┴─────┴───┘
```

Use the other arrows to swap in other directions. If a swap is impossible, A moves to the far end of the row or column. This also lets you move a window out of a stack.

Add **Shift** to camera movement or resizing to go to the next boundary. When selecting a window by direction, Shift skips completely hidden windows.
