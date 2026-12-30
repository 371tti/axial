# Window swapping

[Contents](../index.md)

To swap browser A on the left with terminal B on the right, left-click A and press **Mod + Ctrl + Shift + →**. Mod defaults to Super. If there’s a gap, the first press closes it. Press again when the edges touch.

[▶ Swap two adjacent windows](../../assets/swap.mp4)

![Approach, swap with one or two neighbors, align edges or meet at a corner](../../assets/window-swap.svg)

| Before moving right | One press |
|---|---|
| A overlaps another window | A alone moves to the first gap large enough to fit. |
| A and B have a gap | A stops just before the nearest neighbor B. |
| A and B share an edge | A swaps with the first region matching its top and bottom edges. In the third row, B and C move together. |
| Nothing ahead, with a neighbor touching above or below | A aligns with a neighbor’s edge. In the bottom two rows, A lines up its right edge, then moves again to touch at a corner. |
| No candidate ahead or alongside | Nothing moves. |

**Swap requirements.** Window edges must cover all four sides of the neighboring region without gaps. The perimeter must cut through no window, and both sides must move by whole grid steps. Interior gaps are fine. For vertical swaps, match left and right edges. Corner contact alone cannot trigger a swap.

Normal windows participate even offscreen. Minimized, maximized and fullscreen windows are excluded. Focus stays on A. The camera follows if A would extend outside the view.

[Move and resize](windows.md) · [Arrange distant windows](wmc.md) · [Selection rules](../development/wm.md#swap)
