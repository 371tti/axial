# Window search and layout with WMC

[Contents](../index.md) · [Commands](../reference/wmc.md) · [Editing keys](../reference/keys.md)

| Keys (Mod defaults to Super) | Initial text | Action |
|---|---|---|
| Mod + M | `move` | [▶ Move the camera to a window](../../assets/move.mp4) |
| Mod + C | `call` | [▶ Bring a window here](../../assets/call.mp4) |
| Mod + / | Empty | Choose a command |

## Search and confirmation

Press **Mod + M** → `ala` → **Tab** → **Enter** to go to Alacritty. Start with **Mod + C** to bring Alacritty here instead. Use [`title:` or `pid:`](../reference/wmc.md#find-a-target) to distinguish similar names.

- **Tab / Shift + Tab** cycle forward and backward. With **↑ ↓**, press **Enter** once to insert the selection and again to execute. Clicking a candidate also inserts it.
- **Esc** clears the selection or closes the palette without applying. During IME composition **Enter** commits only the text.

![Move, call and horizontal or vertical splits](../../assets/window-wmc.svg)

## Horizontal and vertical splits

[▶ Side by side](../../assets/split.mp4) Open Chromium and Alacritty. Press **Mod + C** → `chr` → **Tab** → `|` → `ala` → **Tab**. Press **Enter** when Chromium appears on the left and Alacritty on the right. Review the preview again if the layout changes.

![Side-by-side preview with column and row counts](../../assets/screenshots/layout-preview.png)

[▶ Stacked](../../assets/vertical.mp4) Replace `|` with `/` for Chromium below Alacritty. [Layout expressions](../reference/wmc.md#layout-expressions) also support gaps and overlaps.

## History and inspection

- [▶ Recall a command](../../assets/history.mp4) Press **Mod + /** → **↑** to edit the last command. History belongs to each seat. Closing a window removes entries that reference it. Typing `(` or `"` inserts a pair or surrounds selected text.
- [▶ Window details](../../assets/info.mp4) Open **Mod + /**. Use `info chr` → **Tab** → **Enter** to inspect Chromium, or `info stats` → **Enter** for [frame statistics](../development/performance.md). **Enter** refreshes the values. **Esc** returns to editing.
