# Default shortcuts and mouse controls

[Contents](../index.md)

**Mod** means either Super key. [Change bindings](../configuration/input.md) · [`shortcuts` reference](config.md#shortcuts) · [Default YAML](../../../config.yaml)

## Camera and windows

Left-click the [window to control](../controls/windows.md). Modifiers must match exactly. Move the mouse without pressing a button.

| Hold | ← ↑ ↓ → | Mouse motion |
|---|---|---|
| Mod | Pan one cell | Pan |
| Mod + Shift | Pan to the next boundary | — |
| Mod + Ctrl | Carry the window with the camera one cell | Carry the window with the camera |
| Mod + Ctrl + Shift | Approach, [swap](../controls/swap.md) or align corners | — |
| Mod + Alt | Resize to the next grid line | Resize in cells |
| Mod + Alt + Shift | Resize to the next boundary | — |
| Mod + Ctrl + Alt | Focus the next window and [follow it if it is offscreen](../controls/windows.md) | Carry and resize the window |
| Mod + Ctrl + Alt + Shift | Skip fully hidden windows when focusing | — |

- Hold **Mod** to zoom out to 90% by default. Use the vertical wheel to zoom with any of the four combinations that omit Shift. **Mod + PageUp / Mod + PageDown** zooms in or out around the center. **Mod + 0** resets position only. Zoom returns to 1:1 when the last seat holding Mod on that Viewport releases it.
- In apps that support it, **drag** the title bar to move or an edge or corner to resize without Mod. Zoom is disabled during a window drag. Edge resizing and Swap require normal windows.
- **Hold to repeat** any arrow action above, keyboard zoom or volume adjustment. The two axes repeat independently. The last direction pressed wins on each axis. Set [`keyboard.repeat_rate`](config.md#keyboard) to zero to disable repeat.

## Launch, display and close

| Keys | Action |
|---|---|
| Mod + Enter / Home + Enter | Launch Alacritty / `terminal` (Konsole by default) |
| Mod + /, Mod + M, Mod + C | Open [WMC](../controls/wmc.md) empty, with `move ` or with `call ` |
| Mod + F | Leave maximized or fullscreen state and resize to fill the grid as a normal window |
| Mod + H / Mod + Tab | Minimize / restore here, most recently minimized first across all seats |
| Mod + Q | Request close. Hold for five seconds after the warning to attempt a [force quit](../controls/windows.md). Failed warning delivery, key release or loss of focus cancels it |
| Mod + F6 | Press and release on a [shared keyboard](../configuration/input.md) to cycle through its assigned seats |
| PrintScreen | Use grim to [save the current Viewport as PNG](../integrations/sharing.md) |
| Volume up / down, mute, mic mute | Adjust volume in 5% steps or toggle output or microphone mute |
| Play/pause, play, pause, stop, previous, next | Control an MPRIS player with [media keys](../configuration/programs.md) |
| Ctrl + Alt + F1–F12 | Switch VT from a physical keyboard |
| Ctrl + Alt + Esc | Log out locally. In the [RD client](../integrations/rd.md), return to the local desktop and stay connected |

When an app inhibits shortcuts, physical VT switching still works. To log out during inhibition, save your work and press **Ctrl + Alt + Shift + Esc** on a physical keyboard.

Setting [`shortcuts.commands`](../configuration/programs.md) or `shortcuts.wmc` replaces that entire list of defaults. The [DMS preset](../../../examples/dms.yaml) adds **Mod + Space** for the launcher and **Mod + V** for clipboard history.

## In the palette

| Keys | Action |
|---|---|
| Tab / Shift + Tab | Complete the next / previous candidate. Tab accepts a highlighted candidate first |
| ↓ / ↑ | Select a candidate. ↑ on empty input opens history. Both browse history when already browsing or when there are no candidates |
| Enter | Complete a highlighted candidate, otherwise apply the command or refresh open details |
| Esc | Clear the highlight, return from details or close without applying |
| Ctrl + P / Ctrl + N | Browse older / newer history for this seat. Past the newest entry, return to the draft |
| ← / →, Ctrl + ← / →, Home / End | Move by character, by word or to the start/end of the line. Add Shift to select |
| Backspace / Delete | Delete the selection. With no selection, delete the previous / next character or add Ctrl to delete by word |
| Ctrl + A, C, X, V, Z, Y | Select all, copy, cut, paste, undo, redo |

Edit palette bindings in [wmc.yaml](../../../wmc.yaml).
