# Camera and window controls

[Contents](../index.md) · [Default keys](../reference/keys.md)

**Mod** defaults to either **Super** key. Click a browser and press **Mod + →**. The camera moves right and windows slide left. Add **Ctrl** to keep the browser in place on screen.

| Hold | → | Shift + → | Mouse motion |
|---|---|---|---|
| Mod | [▶ Pan one cell](../../assets/pan.mp4) | [▶ Pan to boundary](../../assets/edge.mp4) | [▶ Pan](../../assets/mouse-pan.mp4) |
| Mod + Ctrl | [▶ Carry one cell](../../assets/carry.mp4) | Approach or [swap](swap.md) | [▶ Carry window](../../assets/mouse-carry.mp4) |
| Mod + Alt | [▶ Resize to grid](../../assets/resize.mp4) | [▶ Resize to boundary](../../assets/resize-edge.mp4) | [▶ Resize](../../assets/mouse-resize.mp4) |
| Mod + Ctrl + Alt | [▶ Focus right](../../assets/focus.mp4) | [▶ Skip fully hidden windows](../../assets/focus-visible.mp4) | [▶ Carry and resize](../../assets/mouse-both.mp4) |

![Pan, carry a window or resize its right edge](../../assets/window-controls.svg)

## Movement and resizing

- **Arrow keys** repeat when held. Combine axes to move diagonally. **Mod + Alt + →** extends the right edge. Keep the modifiers held and press **←** to retract it. Release Mod to choose a new edge on either axis.
- **Move the mouse** without holding a button. The pointer stays still. The first motion picks the resize edge. Change modifiers to choose again. Supported apps also allow dragging title bars and borders without Mod.
- **Boundaries** come from normal windows and cameras. A rightward pan looks for the next right edge. Resizing considers both left and right edges. Movement stops if none qualify.
- **Directional focus** includes offscreen normal windows. The camera moves just enough to show the window, favoring the edge in the direction of travel if it cannot fit. When you click to focus, movement starts on release.

## Zoom and multiple displays

- [▶ Zoom](../../assets/zoom.mp4) Use **Mod + wheel** or **Mod + PageUp / Mod + PageDown** to zoom around the center. The pale frame returns to 1:1 when the last operator on that [viewport](../concepts/world.md) releases Mod.
- [▶ Return to origin](../../assets/origin.mp4) **Mod + 0** resets only the camera position.

To cross a [shared display edge](../configuration/displays.md), release Mod and finish dragging. **Mod + F6** switches the seat receiving input from a [shared keyboard](../configuration/input.md).

## Window states and closing

- [▶ Fill the grid](../../assets/fill.mp4) **Mod + F** leaves maximized or fullscreen mode and fills the grid as a normal window. You can carry maximized and fullscreen windows. Resizing and swapping require normal windows.
- [▶ Minimize](../../assets/minimize.mp4) **Mod + H** hides the focused window.
- [▶ Restore](../../assets/restore.mp4) **Mod + Tab** restores the last window minimized by any seat to this view, preserving its size and state. Use [WMC](wmc.md) to find a window by name.
- [▶ Close](../../assets/close.mp4) **Mod + Q** requests a close. **Hold for five seconds after the warning to attempt a forced quit.** Other windows in the process may close and unsaved work may be lost. Release to cancel.
