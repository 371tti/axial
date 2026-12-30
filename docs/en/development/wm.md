# Placement, hit testing and animation

[日本語](../../jp/development/wm.md) · [Contents](../index.md)

At the [WM boundary](../../../crates/axial-wm/src/api.rs), `update` commits the operation. Its `WmResponse` specifies input disposition, redraw demand and ordered actions. Several placement changes can share one redraw while focus and configure actions retain their order. The WM borrows `DesktopView` for the call only.

## Three rectangles for one window

| Rectangle | Changes on | Used for |
|---|---|---|
| WM target | Acceptance of an operation | Movement, [Swap](../controls/swap.md), directional focus, input projection |
| Animated frame | Frame time advances | Content, children, corners, border and backdrop blur |
| Committed window geometry | Application of a surface update | Available content and input regions |

During an [animation](../../../crates/axial-wm/src/animation.rs) from X = 0 to 100, another +100 at displayed X = 40 moves the image from 40 to 200. Input immediately uses 200. Keep fractional precision at the new start and never write interpolated values back to integer targets. Camera motion alone creates no window transitions.

During resize, a configure ACK alone leaves pixels unchanged. Align committed content to the frame’s top left at viewport scale. Clip overflow and extend edge texels across temporary gaps without extending input. Replace new content without restarting interpolation. A final size below the request can leave margins.

A close request alone starts no exit animation. On unmap or destruction, detach the last toplevel and children in paint order. Exclude the snapshot from input, focus and frame callbacks. Release animation references on remap, settings changes or expiry. Submitted images survive until [GPU completion](buffers.md).

## Projection and rounding

A [world](../concepts/world.md) rectangle uses half-open `i64` intervals `[x0,x1) × [y0,y1)`. Both dimensions are positive. A shared edge gives no overlap. Subtract integer coordinates before conversion to floating point to preserve precision far from the origin. At unit scale, top-left projection differs by one row between edges and pixel indices.

```text
edge  = (x - viewport.x0, viewport.y1 - y)
pixel = (x - viewport.x0, viewport.y1 - 1 - y)
```

Center the largest whole-cell area in the rotated unit-scale viewport and align its lower left to the world grid. Give the extra pixel of odd remainders to the right and top. Pan in grid steps. Launch and [WMC sizing](../reference/wmc.md) use the same unit-scale viewport including panel reservations.

## Multiple seats and shared state

- Window IDs survive remapping the same toplevel and are never recycled within a session. Placement, stacking and minimization order are shared. Cameras belong to viewports. Targets, moving edges and sub-grid remainders belong to seats.
- Apply concurrent deltas in event order to the latest target. Reusing the start rectangle would undo another seat’s movement. Resize fixes the current opposite edge. The first successful expansion selects a moving edge per axis. A rejected expansion selects none.
- Translate the restore rectangle with a moved maximized or fullscreen window. Camera and seat changes leave both rectangles intact. Within each viewport, remove the accent only after the last seat leaves the window.

## Swap

The [boundary search](../../../crates/axial-wm/src/navigation.rs) determines which neighbors move in the [Swap examples](../controls/swap.md). For a rightward swap, extend a rectangle from the right edge of the focused normal window A, keeping its height fixed. Include offscreen normal windows. Contact at a single corner does not count as a neighbor ahead.

1. If A overlaps another window, move A alone to the first grid position that fits the entire window. With a gap ahead, close it first. Only attempt an exchange if edges already touch at the start of the step.
2. Select the **first rectangle whose entire perimeter is lined by window edges inside it and cuts through no window**. Several windows may form one side. Interior gaps are allowed. Even a one-pixel break in the perimeter disqualifies that rectangle.
3. Move A right by the rectangle’s width and every window inside left by A’s width. Apply the plan together only if both distances are whole horizontal grid steps and every destination is representable. Otherwise nothing moves. For a vertical exchange, use heights and vertical steps.

For example, on a 10 px grid, a 60 px wide A touches two stacked 40 px wide windows. If this column alone completes the perimeter, A moves 40 px right and both neighbors move 60 px left. The next column stays put. Dimensions, relative positions within the group, stacking and focus stay intact.

## When focus moves the camera

[Directional navigation](../../../crates/axial-wm/src/navigation.rs) considers normal windows centered ahead, including offscreen ones. Prefer positive perpendicular overlap, then compare forward edge distance, perpendicular center distance, stacking order and ID. The variant excluding fully hidden windows tests the union of foreground rectangles without sampling alpha.

Directional commands and WMC apply the smallest necessary grid movement immediately. A click raises on press. Deliver the seat’s final button release before adjusting the camera to the current rectangle if focus remains. Earlier movement would change application coordinates between press and release.
