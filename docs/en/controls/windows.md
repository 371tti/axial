# Move the view or carry a window

[日本語](../../jp/controls/windows.md) · [Contents](../index.md)

**Mod** defaults to either Super key. Click a window, then try each row with the right arrow.

| Hold and press → | What moves right |
|---|---|
| Mod | The camera. Windows slide left on screen |
| Mod + Ctrl | Camera and selected window together. The window stays under your eyes |
| Mod + Alt | The right edge. Press ← to shrink it. Release Mod to choose another edge |
| Mod + Ctrl + Alt | Focus. The camera moves just enough to reveal the next window |

[![Move the camera, carry the window, or extend the right edge](../../assets/window-controls.svg)](../../assets/pan.mp4)

Arrows step one cell. Add **Shift** to pan or resize to the next boundary, turn carry into [Swap](swap.md), or skip fully hidden windows when focusing.

## Mouse without buttons

Move the mouse instead of pressing an arrow. Only the last row changes meaning. **Mod + Ctrl + Alt** carries and resizes together. Drag a title bar to leave the camera in place.

**Mod + wheel** zooms around the center. Release Mod to see the pale frame at 1:1. **Mod + 0** returns to the origin. For distant windows, [jump by name](wmc.md).

## Fill, hide and restore

- **Mod + F** resizes a normal window to the view’s grid. Swap still works. Use `restore` to leave maximized or fullscreen mode.
- **Mod + H** minimizes. **Mod + Tab** brings back the last minimized window in the current view. All seats share this order.
- **Mod + Q** asks the app to close. Holding for five seconds after the warning can close other windows in that process and lose unsaved work. Release to cancel.

[Default keys](../reference/keys.md) · [Window state commands](../reference/wmc.md) · [Placement rules](../development/wm.md)
