# Partial composition and damage history

[Contents](../index.md)

A [draw list](../../../src/draw.rs) evaluates WM placement and applied surface trees at one time. The renderer consumes a target, ordered items and time without interpreting windows or focus. A list prepared while checking demand is reusable only during the same event dispatch, while input state and cursor inclusion remain unchanged.

## Baseline revisions for damage tracking

[`Composition::update`](../../../crates/axial-core/src/damage.rs) evaluates a source. Each consumer passes its own revision to `changes.damage(previous)`. Checking demand and scheduling notifications leave history untouched.

| Owner | When the baseline advances |
|---|---|
| Surface | New pixels have been retained. |
| Viewport / Window | Composition evaluation. Content and cursor histories are distinct. |
| [Render target](../../../crates/axial-renderer/src/frame.rs) | Completion of the corresponding GPU submission. |
| Physical output | Its own page flip. |
| Capture session | Successful delivery with `ready`. |

While B displays revision 6, render revision 7 into A, which still holds 5. A needs changes 6 and 7. A capture session last served at 4 needs 5 through 7. If only capture fails, A stays at 7 and capture stays at 4. A changed source, expired history or failed transfer requires a full refresh for the affected consumer.

## Damage region reduction

1. Map `damage` and `damage_buffer` to image coordinates with the committed transform. For stationary standard quads with unchanged UVs, project changes including bilinear neighbors when shrinking. Sample nearest at native size and above. Movement damages both old and new footprints.
2. [Visibility](../../../crates/axial-core/src/damage/visibility.rs) rounds damage outward and opaque cover inward. At full opacity with the default shader, XRGB covers its bounds while ARGB covers only declared opaque regions. Preserve corners and filtering edges. Track hidden image revisions to reveal current pixels when the cover moves.
3. Swapping two contiguous groups changes order only in their overlap. Compare by position when blur or transitions are involved or a swap cannot be proven. Always draw in the new order.
4. Blur samples the backdrop composed so far. Store visible changes in history and expand the input footprint during reconstruction. Anchor the sampling grid to the physical output origin and propagate changes through overlapping blurs.

First use, rotation changes, VT resume, physical lock, camera motion, zoom, custom vertex shaders and out-of-range curve controls require full composition. Empty damage can still require synchronization, copies or presentation. [Frame callbacks](frames.md) and idle inhibition use their own visibility rules.

## Commands and color

[Recorded commands](../../../crates/axial-renderer/src/commands/replay.rs) must match target, rotation, area, layout, shader generation, timing instrumentation and ordered images and constants. Weak references identify images because handles can be recycled. Replaying commands still requires [leases and synchronization](buffers.md) on every submission.

On the proprietary NVIDIA driver, Axial [sets `SIMULTANEOUS_USE`](nvidia.md) to reduce CPU time when recording again.

Blend premultiplied linear RGB with source-over. Decode XRGB from sRGB with α = 1. For ARGB use `decode(rgb / α) × α` when α > 0 and black otherwise. Never transfer-encode alpha. Apply opacity and corner coverage to both RGB and alpha. Encode the final image including the background to sRGB once. See [shader inputs and outputs](../api/shader.md).
