# Swap neighbors

[日本語](../../jp/controls/swap.md) · [Contents](../index.md)

Click A and press **Mod + Ctrl + Shift + →**. If there’s a gap, the first press closes it and the second swaps A and B. Rotate the example for any other direction.

[![Five rightward moves. Select the diagram to play the clip](../../assets/window-swap.svg)](../../assets/swap.mp4)

| To the right of A | One press |
|---|---|
| Another window overlaps A | Move A to the first gap large enough to hold it |
| A gap | Stop just before the nearest window |
| Edges touch | Exchange regions of matching height. Two stacked neighbors can move as a pair |
| Nothing | Align right edges with a neighbor above or below. Press again to meet at a corner |

**Nothing moved?** Check that both regions line up at the top and bottom. Minimized, maximized and fullscreen windows are excluded. Focus stays on A.

[Move and resize](windows.md) · [Arrange distant windows](wmc.md) · [Selection rules](../development/wm.md#swap)
