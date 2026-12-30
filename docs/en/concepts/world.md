# One world, several views

[日本語](../../jp/concepts/world.md) · [Contents](../index.md)

The **World** is a single plane containing every window. A second monitor or a remote connection can show the same window.

```text
World     [ Editor ]  [ Terminal ]  [ Video ]
          └──── Viewport A ──────┘
                      └──── Viewport B ─────┘

Seat A → Viewport A → Output
Seat B → Viewport B → RD
```

| What changes | Where you see it |
|---|---|
| Viewport (camera) | Position and zoom of one view. Panning A leaves B in place |
| Window | Geometry and stacking. Moving Terminal changes both A and B |
| Seat | Pointer and keyboard focus. Two people can point independently in one Viewport |
| Output | The image on a monitor. A virtual RD or MCP Viewport needs no monitor |

**A separate Viewport still shares the user's desktop.** Choose read-only access in [RD](../integrations/rd.md) or [MCP](../integrations/mcp.md) to allow viewing alone.

## Grid and coordinates

World X increases rightwards and Y upwards. Both can be negative. A default cell is 120 × 135 px, so 1920 × 1080 fits 16 columns by 8 rows. Leftover pixels are divided between opposite edges.

![Design and Editor frames with Iris and Atlas pointers](../../assets/screenshots/mcp-cursors.png)

Hold **Mod** to see other Viewports by name and outline. Cursor labels identify seats. **Mod + F6** routes a shared keyboard to its next seat. For single-seat applications, check the input owner in [WMC `info`](../controls/wmc.md).

[Assign devices](../configuration/input.md) · [Arrange outputs](../configuration/displays.md) · [Carry a window](../controls/windows.md) · [Try two seats on one viewport](../development/testing.md)
