# Window search and layout with WMC

[Contents](../index.md) · [Commands](../reference/wmc.md) · [Editing keys](../reference/keys.md)

| Keys (Mod defaults to Super) | Initial text | Action |
|---|---|---|
| Mod + M | `move` | Move the camera to a window |
| Mod + C | `call` | Bring and arrange windows here |
| Mod + / | Empty | Choose a command |

## Search and confirmation

Press **Mod + M** → `ala` → **Tab** → **Enter** to go to Alacritty. Use [`title:` or `pid:`](../reference/wmc.md#find-a-target) to distinguish similar names.

- **Tab / Shift + Tab** cycle forward and backward. With **↑ ↓**, press **Enter** once to insert the selection and again to execute. Clicking a candidate also inserts it.
- **Esc** clears the selection or closes the palette without applying. During IME composition **Enter** commits only the text.

[![Move, call and horizontal or vertical splits](../../assets/window-wmc.svg)](../../assets/call.mp4)

## Horizontal and vertical splits

Open Chromium and Alacritty. Press **Mod + C** → `chr` → **Tab** → `|` → `ala` → **Tab**. Press **Enter** when Chromium appears on the left and Alacritty on the right. Review the preview again if the layout changes.

![Side-by-side preview with column and row counts](../../assets/screenshots/layout-preview.png)

Replace `|` with `/` for Chromium below Alacritty. [Layout expressions](../reference/wmc.md#layout-expressions) also support gaps and overlaps.

## History and inspection

- Press **Mod + /** → **↑** to edit the last command. History belongs to each seat. Closing a window removes entries that reference it. Typing `(` or `"` inserts a pair or surrounds selected text.
- Open **Mod + /**. Use `info chr` → **Tab** → **Enter** to inspect Chromium, or `info stats` → **Enter** for [frame statistics](../development/performance.md). **Enter** refreshes the values. **Esc** returns to editing.
