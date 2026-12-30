# Window search and layout with WMC

[Contents](../index.md) · [Commands](../reference/wmc.md) · [Editing keys](../reference/keys.md#in-the-palette)

**Mod + /** opens an empty command field. Mod defaults to Super.

## Search and confirmation

- Press **Mod + M** → `ala` → **Tab** → **Enter** to move the camera just far enough to see Alacritty (`move`).
- Start with **Mod + C** to keep the camera in place and bring Alacritty here, filling the view (`call`).

[Go to a window](../../assets/move.mp4) [Bring a window here](../../assets/call.mp4)

**Tab / Shift + Tab** cycle forward and backward through matches. Use [`title:` or `pid:`](../reference/wmc.md#find-a-target) to distinguish windows with the same name. If you select with **↑ ↓**, press **Enter** once to insert the selection and again to run the command. Clicking a match also inserts it.

Typing `(` or `"` inserts a pair or wraps selected text. **Esc** clears the selection or closes the palette without running the command. During IME composition, **Enter** commits only the text.

## Horizontal and vertical splits

Open Chromium and Alacritty. Press **Mod + C** → `chr` → **Tab** → `|` → `ala` → **Tab**. Press **Enter** when Chromium appears on the left and Alacritty on the right. Replace `|` with `/` for Chromium below Alacritty.

[Arrange side by side](../../assets/split.mp4) [Stack vertically](../../assets/vertical.mp4)

The preview shows column and row counts. Review it again if the layout changes before you confirm. [Layout expressions](../reference/wmc.md#layout-expressions) also support gaps and overlaps.

## History and inspection

- Press **Mod + /** → **↑** to edit the last command. History belongs to each seat. Closing a window removes entries that reference it.
- Open **Mod + /**. Use `info chr` → **Tab** → **Enter** to inspect Chromium, or `info stats` → **Enter** for [frame statistics](../development/performance.md). **Enter** refreshes the values. **Esc** returns to editing.

[Recall the last command](../../assets/history.mp4) [Inspect a window](../../assets/info.mp4)
