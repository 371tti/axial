# Camera and window controls

[Contents](../index.md) · [Default keys](../reference/keys.md)

**Mod** defaults to either **Super** key.

## Move to an offscreen window

Press **Mod + Ctrl + Alt + Arrow** to focus the next window in that direction. The first press of **→** in the clip selects the editor already in view. The second selects the file manager offscreen. The camera pans right while the windows stay in place.

[Mod + Ctrl + Alt + → twice](../../assets/focus.mp4)

Add **Shift** to skip windows completely covered by others. Offscreen windows are still eligible.

[Mod + Ctrl + Alt + Shift + → skips covered windows](../../assets/focus-visible.mp4)

The camera moves just enough to show the window. If the window is too large to fit, the edge in the direction of travel takes priority. When you click to focus, movement starts on release.

## Movement and resizing

**Mod + →** pans the camera one cell to the right. Windows slide left. Add **Ctrl** to keep the focused window in place on screen.

[Mod + → Pan one cell](../../assets/pan.mp4) [Mod + Ctrl + → Carry a window](../../assets/carry.mp4)

Add **Shift** to move to the next boundary. A rightward pan looks for the next right edge of a normal window or camera and stops if there is none. When carrying a window, **Mod + Ctrl + Shift + →** approaches its neighbor or triggers a [swap](swap.md).

[Mod + Shift + → Pan to the next right edge](../../assets/edge.mp4)

**Mod + Alt + →** extends the right edge. Keep the modifiers held and press **←** to retract it. Add **Shift** to resize to the next boundary, including both left and right edges. Release Mod to choose a new edge on either axis.

[Mod + Alt + → Resize to grid](../../assets/resize.mp4) [Mod + Alt + Shift + → Resize to boundary](../../assets/resize-edge.mp4)

![Positions of the pale blue camera frame and window A before and after a pan, carry or resize](../../assets/window-controls.svg)

Hold an arrow key to repeat. Combine horizontal and vertical arrows to move diagonally.

## Mouse controls

Move the mouse without holding a button. The pointer stays still during the operation.

[Mod Pan](../../assets/mouse-pan.mp4) [Mod + Ctrl Carry a window](../../assets/mouse-carry.mp4)

The first motion picks the edge to resize. Change modifiers to choose again.

[Mod + Alt Resize](../../assets/mouse-resize.mp4) [Mod + Ctrl + Alt Carry and resize](../../assets/mouse-both.mp4)

Supported apps also let you drag title bars and borders without Mod.

## Zoom and multiple displays

Use **Mod + wheel** or **Mod + PageUp / PageDown** to zoom around the center. The pale frame returns to 1:1 when the last operator on that [viewport](../concepts/world.md) releases Mod. **Mod + 0** resets only the camera position.

[Mod + wheel Zoom out](../../assets/zoom.mp4) [Mod + 0 Return to the origin](../../assets/origin.mp4)

To cross a [shared display edge](../configuration/displays.md), release Mod and finish dragging. **Mod + F6** switches the seat receiving input from a [shared keyboard](../configuration/input.md).

## Window states and closing

**Mod + H** hides the focused window. **Mod + Tab** restores the last window minimized by any seat to this view, preserving its size and state. Use [WMC](wmc.md) to find a window by name.

[Mod + H Minimize](../../assets/minimize.mp4) [Mod + Tab Restore](../../assets/restore.mp4)

**Mod + F** leaves maximized or fullscreen mode and fills the grid as a normal window. You can carry maximized and fullscreen windows. Resizing and swapping require normal windows.

**Mod + Q** requests a close. **Hold for five seconds after the warning to attempt a forced quit.** Other windows in the process may close and unsaved work may be lost. Release to cancel.

[Mod + F Fill the grid](../../assets/fill.mp4) [Mod + Q Close](../../assets/close.mp4)
