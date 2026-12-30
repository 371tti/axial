# Camera and window controls

[Contents](../index.md) · [Default keys](../reference/keys.md) · [Controls video (47 s)](../../assets/axial-controls.mp4)

**Mod** defaults to either **Super** key. Click a browser and press **Mod + →**. The camera moves right and windows slide left. Add **Ctrl** to keep the browser in place on screen.

| Hold | → | Shift + → | Mouse motion |
|---|---|---|---|
| Mod | Pan one cell right | Pan to the next boundary | Pan |
| Mod + Ctrl | Carry one cell right | Approach or [swap](swap.md) | Carry |
| Mod + Alt | Resize to the next grid line | Resize to the next boundary | Resize |
| Mod + Ctrl + Alt | Focus right | Skip fully hidden windows | Carry and resize |

[![Camera and window controls. Select to watch zooming and panning](../../assets/window-controls.svg)](../../assets/pan.mp4)

## Movement and resizing

- **Arrow keys** repeat when held. Combine axes to move diagonally. **Mod + Alt + →** extends the right edge. Keep the modifiers held and press **←** to retract it. Release Mod to choose a new edge on either axis.
- **Move the mouse** without holding a button. The pointer stays still. The first motion picks the resize edge. Change modifiers to choose again. Supported apps also allow dragging title bars and borders without Mod.
- **Boundaries** come from normal windows and cameras. A rightward pan looks for the next right edge. Resizing considers both left and right edges. Movement stops if none qualify.
- **Directional focus** includes offscreen normal windows. The camera moves just enough to show the window, favoring the edge in the direction of travel if it cannot fit. When you click to focus, movement starts on release.

## Zoom and multiple displays

Zoom around the center with **Mod + wheel** or **Mod + PageUp / Mod + PageDown**. **Mod + 0** resets the position to the origin. The pale frame returns to 1:1 when the last operator on that [viewport](../concepts/world.md) releases Mod.

To cross a [shared display edge](../configuration/displays.md), release Mod and finish dragging. **Mod + F6** switches the seat receiving input from a [shared keyboard](../configuration/input.md).

## Window states and closing

- **Mod + F** leaves maximized or fullscreen mode and fills the grid as a normal window. You can carry maximized and fullscreen windows. Resizing and swapping require normal windows.
- **Mod + H** minimizes the window. **Mod + Tab** restores the last window minimized by any seat to this view, preserving its size and state. Use [WMC](wmc.md) to find a window by name.
- **Mod + Q** requests a close. **Hold for five seconds after the warning to attempt a forced quit.** Other windows in the process may close and unsaved work may be lost. Release to cancel.
