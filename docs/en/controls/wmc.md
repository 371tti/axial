# Find, summon and arrange windows

[日本語](../../jp/controls/wmc.md) · [Contents](../index.md)

**Mod + M** takes you to a window. **Mod + C** brings it here. Type part of the name, press **Tab** to complete and **Enter** to apply. **Esc** cancels.

[![What moves with move and call, followed by horizontal and vertical splits](../../assets/window-wmc.svg)](../../assets/call.mp4)

## Place Settings beside a terminal

Open both windows. Press **Mod + C** → `axial` → **Tab** → `|` → `ala` → **Tab**. When Settings is on the left and the terminal on the right, press **Enter**. Numbers in the preview are columns and rows. Replace `|` with `/` to put the first window below the second.

![Side-by-side preview](../../assets/screenshots/layout-preview.png)

## Inspect without moving

Open the palette with **Mod + /**.

- Type `info` and pick a window to see its process, focused seats and input owner.
- `info stats` updates about once per second. To measure an idle view, open the panel elsewhere and use `info stats viewport:` then **Tab**. The panel’s own frames count too.

**Enter** refreshes. **Esc** ends the subscription and returns to editing.

[Search and layout expressions](../reference/wmc.md) · [Keys](../reference/keys.md) · [Reading stats](../development/performance.md)
