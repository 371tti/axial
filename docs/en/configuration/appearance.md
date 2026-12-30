# Colors, motion and window placement

[日本語](../../jp/configuration/appearance.md) · [Contents](../index.md)

## Colors and borders

In [Settings](settings.md) open **Appearance**, choose **Fixed** and change the accent. Focus another window to check its border, then hold Mod to see the grid and Viewport outline. Use a swatch or numeric fields. Out-of-gamut OKLCH values are brought into sRGB before saving.

- **Desktop** follows the XDG Settings portal for light or dark mode, accent and contrast. If the portal is unavailable, Axial keeps the current palette. [WMC overrides](../reference/config.md#wmcyaml) take precedence.
- **Unfocused border** works in either theme. **Hide border** removes it and **Show border** restores its default color. A custom [shader](shaders.md) determines the final color when enabled.
- Raising **Corner radius** leaves corners touching a screen corner square. A window filling the left half gets rounded corners only on its right side. Small margins at the edge of the grid are ignored.

Enable **Session → Application title bars** and restart Axial to request client title bars. This affects applications that support decoration negotiation. Custom tabs and headers remain visible.

## Reducing motion

Set the duration to zero in **Motion** to make moves, zooms, resizes, visibility changes and border transitions instantaneous. To stay at 1:1 while holding Mod, set the zoom factor to 1 in **Viewport**. This example also hides the grid.

```yaml
animation:
  duration_ms: 0
  mod_zoom: 1
  grid_opacity: 0
```

Restore a nonzero duration and click the arrow in **Motion** to preview easing. Try `[0, 0, 1, 1]` for linear motion or `[0.34, 1.56, 0.64, 1]` for overshoot. Current transitions finish at their targets when settings change. The next action uses the new curve.

## Launch and restore

Choose the width and height in **Viewport**, then select **Placement**. On an empty display with an even number of columns, these settings place the first two windows side by side.

```yaml
initial_size: [50vw, 100vh]
initial_position: avoid
```

- `avoid` scans rows from the top left, falling back to `cascade` if nothing fits. `cascade` starts at the center and steps down and right one cell at a time. Each axis stops at its edge. After both reach the edge, placement starts over at the center. `center` stacks windows in the middle.
- `[8, full]` uses eight columns and the full height. `[960px, 75vh]` requests 960 logical pixels by 75% of the display height. As in [WMC](../reference/wmc.md), Axial rounds to cells using the whole display and respects app limits. Panels may overlap windows because their height is included.
- Initial size applies to new regular windows. Fixed-size windows and popups are exempt. Parented dialogs open centered. When restoring a minimized window, **Mod + Tab** and `restore` reapply placement while preserving size.

## Updates while zoomed out

In **Viewport**, set `thumbnail_fps` to 5 to send at most five frame callbacks per second per Surface visible only outside all 1:1 frames. Normal scheduling resumes when any part enters a 1:1 frame. This leaves composition and app-initiated drawing unrestricted. See [scheduling](displays.md) and [ranges](../reference/config.md#animation).
