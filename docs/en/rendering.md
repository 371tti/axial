# Composition, Shaders, and Animation

[日本語](../jp/rendering.md)

[Architecture](architecture.md) · [World and Rect](wm.md#world-and-rect) · [GPU Synchronization](buffers.md) · [Rendering Schedule](frames.md) · [Optimization criteria](rendering-optimization.md)

## Composition

Core combines WM Layout with WL's committed SurfaceTree and produces a DrawList in Viewport coordinates.

```rust
struct DrawItem {
    rect: RenderRect,
    uv: [[f32; 2]; 4],
    content: Content,
    clip: Option<RoundedClip>,
    shader: ShaderId,
    parameters: Parameters,
}
```

- Use Smithay's ordered traversal for SurfaceTree.
- Apply Buffer Transform, Buffer Scale, Surface Offset, and Subsurface Position.
- Distinguish XDG Window Geometry from Surface-local coordinates.
- Follow the Protocol rules for Popup coordinates, draw order, and Grab.
- Represent rotation, flipping, and cropping with UVs.
- Cull against Visual Bounds that include Shader transformations.
- Do not cull content whose Visual Bounds cannot be guaranteed.
- Allow multiple DrawItems to reference the same Texture.
- Build the DrawList immediately before execution. Do not accumulate unexecuted DrawLists.

Keep logical geometry distinct from visual transformations. WM defines the rendering contract and Bounds even when a Shader transforms the image.

### Surface Effects

`wp_alpha_modifier_v1` is committed per Surface and applies the same multiplier to linear, premultiplied RGB and Alpha. It does not change the input region. Synchronized Subsurfaces wait for the parent Commit.

Expose `ext_background_effect_v1` only when an in-GPU copy of the composition target is possible. Clip the requested region to the Surface and account for the camera and animation. Save the background immediately before drawing the target Surface and apply a weighted 5×5 average in physical pixels. Allocate the intermediate image on demand and reuse it when its dimensions match. No CPU readback or screen-sharing permission is required.

## Renderer

Renderer takes a RenderTarget, DrawList, and rendering time as input. It does not know about Windows, Surfaces, or the World.

```rust
impl Renderer {
    fn render(
        &mut self,
        target: RenderTargetId,
        items: &[DrawItem],
        time: RenderTime,
    ) -> Result<(), RenderError>;

    fn poll_completion(&mut self) -> Result<Completion, RenderError>;
}
```

```text
Required Uploads
    → Graphics Pipeline
    → Ordered Draws
    → Hardware Blending
    → RenderTarget
```

- One PhysicalDevice / LogicalDevice / Graphics Queue.
- At most one GPU Submission at a time.
- Use Vulkan Dynamic Rendering and Synchronization2.
- Generate vertices in the Vertex Shader.
- Use GPU fixed-function operations for Rasterization, Clipping, Scissor, and Blending.
- The initial implementation may use ordinary Descriptor Sets and one Draw Call per DrawItem.
- Do not use Batching that changes draw order.

### Partial composition

Use bilinear filtering only when shrinking a Surface texture. Use nearest sampling at native size and when enlarging. This requires no mipmap generation or additional rendering pass.

Until commit, WL retains up to 64 requests each for `damage` and `damage_buffer`, expanding the last rectangle to cover overflow. Map them into texture coordinates using the committed UVs. For standard quads with unchanged geometry and UVs, project each intervening change separately, including the filtering footprint. An attachment with unknown damage or missing texture history repaints the entire item.

Each Viewport and individual Window source tracks draw order, geometry, color, UVs, opacity and image generations separately for Content and Cursors. Viewport name tabs belong to Content. Seat tags belong to Cursors and are omitted from individual Window captures. Cursor commands form an optional suffix drawn directly over Content in the same image. Cursor-free captures leave cursor history intact. Switching modes erases old cursor positions and paints any newly visible cursors.

When paint order changes, pair items with matching rectangles from both ends and compare their content, including colors, UVs and texture generations. If the remaining sequence swaps two contiguous blocks, only their overlap can change due to order alone. Add intersections between the bounding box of the block with fewer items and each rectangle in the other block. Compare by position if the swap cannot be confirmed or either block contains blur or a transition. Always submit the new paint order to the GPU. [Measurements](damage-benchmarks.md#draw-order-gpu)

Surfaces and both layers retain the last eight changes as regions without holding client images or buffer references. Repaint the entire frame if composition history is insufficient.

Clip old and new bounds to the logical output and round outwards. Retain up to 32 rectangles for composition and 16 for uploads and capture copies. For composition, if the bounding box of two overlapping rectangles exceeds the sum of their areas and the pieces fit the budget, subtract just the overlap. This keeps an L-shaped update from filling a hidden corner. Uploads, copies and blur inputs merge overlaps. At capacity, merge the next rectangle where it adds the fewest pixels. Record visible changes to backdrop blur in history. Expand the input footprint needed for reconstruction at draw time.

[Occlusion culling](../../crates/axial-renderer/src/damage/visibility.rs) retains each item's visible region in paint order after subtracting opaque foreground pixels. Use this region both to clip content changes on stationary quads and to select draw commands. Repaint both footprints when an item moves. Keep tracking image revisions while hidden so that newly exposed pixels show the latest content.

- With the default shader at full opacity, solid colors and XRGB textures cover their whole rectangle. ARGB textures cover only the regions the client declares with `wl_surface.set_opaque_region`. Changes and removals take effect with the surface commit, even without a new buffer attachment.
- Round covers inwards. Preserve corner boxes, moving edges and boundaries where downsampling can mix in transparent pixels. Exclude covers overlapping inputs of earlier blurs. Keep a visible rectangle intact if splitting it would exceed the limit.
- Unit-scale Viewports share geometry only. Normalize projected integer coordinates and compare bounds and opaque interiors in paint order. Recompute regions affected by placement changes on demand. Handle one moving cover separately at its current position. Other scales and individual Window captures keep local geometry.
- Keep images per target and histories per source. Occlusion does not change [frame callbacks](frames.md) or idle inhibition.

After rotation into physical pixels, clear a single rectangle using its render area. For multiple rectangles, begin rendering once, clear the affected areas and switch scissors per rectangle. Keep paint order within each rectangle. Prepare uploads and synchronization only for sampled images. Empty damage preserves required synchronization, copies and presentation.

Bound standard vertex transitions by both endpoints and repaint time-dependent fragment shaders within their items on each submission. Check for changes in the backdrop sampled by each fragment. Rebuild the affected fragments and propagate changes through overlapping blurs. Group fragments when the blur itself moves. Use full composition on first use, rotation changes, VT resume, physical lock, camera motion or zoom, custom vertex shaders and curves with out-of-range controls.

[Background blur](wmc.md#session-commands) uses a radius in output pixels. Up to 4 px, it pairs adjacent texels with bilinear filtering to apply a tent filter at full resolution. For larger radii, it averages only the composited backdrop in 4×4 or 2×2 blocks until the radius fits within four texels, then takes at most 25 samples. A 32 px radius uses 1/8 resolution per axis and 512 px uses 1/128. The passes share at most two scratch images. The final pass upsamples bilinearly and clips rounded corners at output resolution.

The sampling grid starts at the physical output origin. Damage tracking, occlusion and backdrop copies use the same footprint, including the source blocks and neighbours needed for interpolation. [4K GPU measurements](damage-benchmarks.md#blur-resolution)

Record the commands and Barriers required for Upload, Draw, and external output directly. Do not introduce a generic RenderGraph, Operation Graph, or automatic Hazard Analysis.

## Shader / Animation

WM may register trusted Shaders at startup. Compile Shaders from Slang to SPIR-V.

Shaders share a fixed interface with the following inputs.

- Rectangle coordinates and UVs
- Texture / Sampler
- Fixed-format Element Parameters
- Viewport Parameters
- Relative rendering time

Validate the Shader Interface and required Device Limits. The Vertex Shader generates vertices, transforms coordinates, and applies visual transformations. The Fragment Shader handles Sampling, color conversion, decoration, and visual effects.

Limit writes from rendering to the Color Attachment. Do not introduce arbitrary Storage Buffer / Image writes, Compute Shaders, or dynamic Interface generation. Shaders are trusted WM code. Do not isolate external Shaders.

[Border and grid decorations](guide/settings.md#border-and-grid-shaders) use the standard vertex shader and a fixed fragment entry point that calls the user's `decorate(Decoration d)`. Compilation or interface errors stop startup. A failed reload keeps the current shader.

### Decoration animation

After input dispatch, Core reports each Seat's Viewport and keyboard focus to the WM. The WM groups Seats that focus the same Window in the same Viewport. The border returns to its unfocused color when the last Seat leaves. An interrupted transition continues from its current blend.

`progress` and `motionProgress` are linear fractions of the configured duration. Both reach 1 at completion or immediately when duration is zero. The WM applies the configured easing to the color mix `amount` and clamps it to 0–1. The shared fragment entry point blends premultiplied linear RGBA for both built-in and custom shaders.

The Window surface, subsurfaces, backdrop blur, closing snapshot and outline share the interpolated frame and corner selection. The fragment shader measures distance to the outline in screen pixels before output rotation and multiplies premultiplied RGBA by coverage. Damage tracking includes changes to the frame, radius and corner selection. Custom functions apply to Window borders, the normal view outline, other Viewport borders and the grid. Axial retains control of content clipping.

The default border draws four strips wide enough to include the arcs. A custom border covers the entire rectangle. Decoration state forms part of the draw item. A focus transition requests another frame only while the border is on screen and the transition is in progress. Once it finishes, elapsed time alone causes no damage.

### Animation

Interpolate [placement in the World](wm.md#world-and-rect) for display. Input uses the [target placement](wayland.md#input-hit-testing).

Use the same rectangle interpolation for geometric changes to Windows and Viewports. Commit the target Rect when an operation is accepted. Do not rewrite logical coordinates every frame for rendering. Disabling animation must not change WM operation results.

1. On first change, use the previous rectangle as the start value. For a new operation during a transition, use the interpolated result at that time, including fractional values, as the next start value. Add the new movement to the previous **target**. For example, if X is moving from 0 to 100, entering +100 again at 40 makes the display move from 40 to 200.
2. Retain a start rectangle and start time per target. Use the target's Rect as the end value. During zoom operations, derive the display target range from the ordinary Rect. Do not write interpolation fractions back into the committed integer Rect.
3. Use one shared time per frame and interpolate all four edges in the Shader with `mix(from, target, easing(t))`. Progress reaches 1 at the end. If duration is zero, use the target immediately. Keep rectangle width and height positive during interpolation.
4. Project each Window's interpolated result into each Viewport's interpolated visible range. Camera-only movement must not create transitions for individual Windows. A Window transition is shared by every Viewport that sees it and is not cut short when the operating Seat changes.

During a [resize](wm.md#configure), align the top left of the committed XDG Window Geometry with the top left of the animated frame. Keep the content at the Viewport scale. On each axis, clip overflow and extend the edge texels to fill any gap. Respect buffer rotation and the source crop when sampling. The extension adds no input area. Popups remain outside the frame clip.

An ACK alone does not change the display. Replace the content on commit without restarting interpolation. If the client responds with smaller dimensions, leave [padding](wm.md#window) on the affected axes.

On first map, scale from 90% to full size around the center and fade from zero to full opacity. Reverse this on unmap or destruction. A close request alone does not start the transition. Keep only the last drawn toplevel and its subsurfaces in their stacking order, with no input, focus or frame callbacks. Release visual texture references on remap, animation settings changes or expiry. Submitted GPU work retains its own references until completion.

Request rendering at the start. Keep `layout.next_frame` enabled for each Viewport only while visible change continues. Account for targets that enter the screen along the path. Redraw if display of the final state fails. Do not continuously render to external buffers without capture requests.

Do not introduce an Animation Engine, TransitionTable, or Keyframe Registry.

## Color / Alpha

With `theme: relative`, read `org.freedesktop.appearance` from the [XDG Settings portal](guide/settings.md#follow-the-shell-colors) outside the render loop at startup and on change notifications. The WM derives colors from `color-scheme`, `contrast` and `accent-color`, then converts the background and accent to linear RGB. Draw the background below all layers. Premultiply borders and the grid by their current opacity before passing them to the shader. Client content and the lock screen keep their own colors.

The initial color space is sRGB. The compositing representation is Linear RGB + Premultiplied Alpha.

| Input | Alpha representation | Conversion to Linear Premultiplied |
|---|---|---|
| XRGB8888 | Opaque | `Decode(RGB)`, Alpha = 1 |
| ARGB8888 | Premultiplied Encoded | `Decode(RGB / Alpha) * Alpha` |

Assume Client Content is sRGB. When Alpha is 0, set RGB to 0. Do not apply a TransferFunction to Alpha itself.

Read ARGB8888 from a UNORM Texture and convert explicitly in the Shader. Initial Sampling is limited to Nearest.

Fixed-function blending uses premultiplied source-over with the following settings.

```text
ColorBlendOp   = ADD
SrcColorFactor = ONE
DstColorFactor = ONE_MINUS_SRC_ALPHA
AlphaBlendOp   = ADD
SrcAlphaFactor = ONE
DstAlphaFactor = ONE_MINUS_SRC_ALPHA
```

Shader output is Linear Premultiplied. The final image, including the background, is opaque. Encode it to sRGB for Scanout.

Draw directly when the target GPU supports a compatible sRGB Attachment and Export / Scanout path. Otherwise use a Linear Attachment and a final Encode Pass.

During [Phase 0](validation.md#phase-0--hardware-verification), select one path for the initial implementation. Do not add a generic mechanism to switch between both. Do not apply the TransferFunction twice.

HDR, wide gamut, ICC Profiles, and generic Color Management are out of scope.
