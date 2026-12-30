# Shader API

[日本語](../../jp/api/shader.md) · [Contents](../index.md)

Define `float4 decorate(Decoration d)` in each Slang file [assigned to a border or grid](../configuration/shaders.md). Axial supplies `Decoration` and the fragment entry point. This example keeps the outer pixel and strengthens the inner pixel on focus.

```slang
float4 decorate(Decoration d) {
    float edge = d.edgeDistance();
    if (edge >= 2.0) return 0.0;
    float opacity = edge < 1.0 ? 1.0 : lerp(0.4, 1.0, d.amount);
    return d.color * opacity;
}
```

Return RGBA with **linear RGB and premultiplied alpha**. Borders cover the whole rectangle. Return `0.0` wherever the content should show through. Multiply all four components to adjust opacity as above. Axial clips outside the outline.

## Where the function runs

| `shaders` | Scope and exceptions |
|---|---|
| `window_border` | One function for both focus states. No outline on fullscreen or minimized windows. With the unfocused border hidden, drawing stops when focus loss finishes |
| `viewport_border` | Own 1:1 frame when zoomed out and frames of other Viewports |
| `grid` | Background while guides are visible. Skipped when `grid_opacity` is zero |

## Decoration

Coordinates use screen pixels before output rotation. The origin is at the top left, with right and down positive. `origin + pixel` gives the fragment position within the Viewport.

| Type and name | Meaning |
|---|---|
| `float2 pixel`, `size` | Offset from the rectangle’s top left and its dimensions |
| `float2 uv` | Normalized position in the rectangle. `pixel = uv * size` |
| `float2 origin`, `viewportSize` | Rectangle’s top left and dimensions of the full Viewport |
| `float radius` | Nearest corner radius, specified in quarter pixels and capped at half the shorter side. Zero for a square corner |
| `float edgeDistance()` | Signed distance to the outline including rounded corners, positive inside |
| `float2 phase`, `pitch` | Grid-only offset and spacing. Use `pixel + phase` for grid coordinates |
| `float4 baseColor`, `activeColor` | Unfocused and focused colors, or transparent and visible colors for guides. Both premultiplied |
| `float4 color` | `lerp(baseColor, activeColor, amount)` |
| `bool active` | True when transitioning to or remaining focused or showing guides |
| `float progress` | Elapsed fraction of the focus or guide transition, 0 → 1 in either direction |
| `float amount` | Eased strength in [0, 1]. Reversal continues from the current value |
| `float motionProgress` | Elapsed fraction of window movement, resize or visibility transition, independent of focus |

`progress` and `motionProgress` use [`animation.duration_ms`](../reference/config.md#animation) and equal 1 at rest or with zero duration. The function receives no independent clock and cannot request continuous repainting. [focus.slang](../../../examples/shaders/focus.slang) uses `t * (1 - t)` to soften the border only during motion.

## Interface validation

Axial compiles the file with its own code to SPIR-V using `slangc` and checks the stage, entry point, inputs, outputs and resource layout. Extra bindings are unsupported. Interface validation cannot establish that arbitrary shader code is safe. See the [rendering implementation](../development/rendering.md) and [API stability](overview.md).
