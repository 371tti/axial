# Window and viewport controls

[日本語](../../jp/guide/controls.md) · [User guide](../guide.md) · [Architecture](../architecture.md)

By default, either **Super** key works as **Mod**. Left-click a window to focus it. Change the bindings in [settings](settings.md).

| Keys | Action |
|---|---|
| Mod + Enter | Open Alacritty |
| Home + Enter | Open a terminal |
| Mod + Q | Close the focused window |
| Mod + H / Mod + Tab | Minimize / restore |
| Mod + 0 | Reset the viewport |
| Mod + M / Mod + C | [Move to a window / bring it here](#wmc) |
| Ctrl + Alt + Esc | Exit Axial. When an RD client holds input, return to the local desktop. |

## Mouse and zoom

Hold Mod and move the mouse to pan while keeping the cursor fixed on screen. No button is required. Add Ctrl to carry the focused window, Alt to resize it, or both to carry and resize. The wheel zooms in every mode.

Motion accumulates independently on each axis. Moves and resizes snap to the grid as you drag, including title bar and frame drags. Application size constraints take precedence.

Maximizing from the title bar covers the same area as WMC `resize <target> full`. The window extends underneath panels that stay on top.

Pressing Mod zooms out around the center of the screen regardless of cursor position and reveals a faint grid behind the windows. The wheel zooms around the point under the cursor. Releasing Mod returns to 100% magnification at the viewport's new position.

The blue outline shows the area you will see on release. Orange outlines mark other viewports, with names in the top left. Outlines appear above windows and pass input through.

## Arrow keys

| Keys | Action |
|---|---|
| Mod + arrow | Pan by one grid step |
| Mod + Ctrl + arrow | Pan and carry the focused window, keeping its screen position |
| Mod + Alt + arrow | Resize the focused window by one grid step |
| Mod + Ctrl + Alt + arrow | Focus a window in that direction and pan just enough to reveal it |
| Mod + Shift + arrow | Pan to the next boundary |
| Mod + Ctrl + Shift + arrow | Swap with the adjacent region or move to the end of the row or column |
| Mod + Alt + Shift + arrow | Resize to the next boundary |
| Mod + Ctrl + Alt + Shift + arrow | Focus in that direction, skipping fully obscured windows, and pan only as needed |

Hold an arrow to repeat after a delay. If you hold opposing arrows, the last one pressed wins. On each axis, the first successful expansion selects the moving edge until you release Mod. For example, expand to the left and then press Right to shrink while the right edge stays fixed.

After directional focus (with or without Shift), a swap or a move to the outer edge, the viewport stays still if the entire active window fits inside the blue outline. Otherwise, it moves by the fewest grid steps needed horizontally and vertically. See the [boundary and focus rules](../wm.md#arrow-key-operations) for windows that cannot fit.

Seats sharing a viewport also share its camera and window layout. Modifiers and key repeat are independent. Operations apply to the latest layout in arrival order.

### Swap

Focus A and press **Mod + Ctrl + Shift + →** once. B and C move left together. Their edges already form a complete rectangle, so D stays in place.

```text
┌─────┬───┬───┐       ┌───┬─────┬───┐
│     │ B │   │       │ B │     │   │
│  A  ├───┤ D │   →   ├───┤  A  │ D │
│     │ C │   │       │ C │     │   │
└─────┴───┴───┘       └───┴─────┴───┘
```

**To move an overlapping window out of the row**, press the same keys while it overlaps another window. For example, if A overlaps B, only A moves, landing to the right of D. The same rule applies to left, up and down. See [how Swap selects a region](../wm.md#swap).

## WMC

| Keys | Action |
|---|---|
| **Mod + M** | `move` the camera to the target without changing its position or size |
| **Mod + C** | `call` a window into the current viewport without moving the camera |

Hold keys to repeat. Use Shift with Left, Right, Home or End to select text, Ctrl + A to select all, and Ctrl with Left, Right, Backspace or Delete to move or delete by word. Ctrl + C/X/V uses the current seat's clipboard. Ctrl + Z/Y undoes or redoes edits. Names such as `foo_bar#12` are accepted and quoted during completion.

**Ctrl + /** opens an empty prompt. All shortcuts let you edit the entire command. **Up / Down** browse the seat's history and **Tab / Shift + Tab** cycle through matches. Press **Enter** to apply the preview or **Esc** to cancel. Even with one match, complete your query before applying.

Press **Tab** on an empty line to cycle through commands. Type `c`, `m`, `p` or `r` followed by **Tab** to complete `call `, `move `, `place ` or `resize ` respectively. Typing `(` or `"` inserts the closing delimiter and places the cursor inside.

To arrange a browser and terminal side by side, type **Mod + C** → `fire` → **Tab** → `|` → `alac` → **Tab** → **Enter**. Titles and IDs distinguish identical names. Filter by `name:`, `title:`, `proc:`, `app:`, `type:dialog`, `pid:`, `tag:` or `#12`. Combine filters with spaces and quote values containing spaces, as in `name:"Visual Studio Code"`.

| Example after `call` | Layout |
|---|---|
| `Firefox#12` | Fill the viewport's grid area |
| `Code#37 \| (Firefox#12 / Alacritty#24)` | Editor on the left, browser above terminal on the right |
| `Code#37:4 \| _:2 \| Firefox#12` | Four columns for the editor, two empty columns, remaining space for the browser |
| `Firefox#12 + Alacritty#24` | Stack both in the same rectangle with the terminal in front |

Use parentheses when mixing operators. The green outline marks the viewport. The preview shows overflow above or to the right when minimum sizes require it. If the target or constraints change, review the updated preview and press **Enter** again.

Use `place #12 -240 0` to move the lower-left corner of window #12 to the grid point nearest (-240, 0) in the World while keeping the camera still.

Press **Ctrl + /** and type `resize <target> width [height]`. Use **Tab** to complete the target. The window snaps to the grid from its top-left corner with a minimum of 1×1 cells. The camera stays still.

| Example | Result |
|---|---|
| `resize Firefox#12 8` | Set the width to 8 cells and keep the height |
| `resize #12 960px 540px` | Snap to the grid size closest to 960×540 pixels |
| `resize #12 50vw 100vh` | Use half the viewport width and align to the top and bottom grid edges |
| `resize #12 100vh` | Keep the width and align to the top and bottom grid edges |
| `resize #12 full` | Fill the viewport's grid area |

Set launch keys and initial text in `shortcuts.wmc` in [config.yaml](../../../config.yaml). Put [wmc.yaml](../../../wmc.yaml) in `~/.config/axial/` to change editing keys, colors and history length the next time you open WMC. Remove overrides for colors you want to inherit from `palette_file`.

See the [WMC specification](../wmc.md) for search and layout syntax.

## Switching TTYs

Use **Ctrl + Alt + F1 through F12** on a physical keyboard. For example, switch from tty3 to tty4 with **Ctrl + Alt + F4** and return with **Ctrl + Alt + F3**. Verify that windows remain and Ctrl and Alt are released. Remote clients and agents cannot switch host TTYs.
