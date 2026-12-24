# World and Window Management

[日本語](../jp/wm.md)

[Architecture index](architecture.md) · [Input hit testing](wayland.md#input-hit-testing) · [Animation](rendering.md#shader--animation) · [WMC](wmc.md)

## World and Rect

World is the two-dimensional space shared by all Windows. Its unit is the pixel. +X points right and +Y points up, and coordinates may be negative on either axis. The origin has no special meaning. No Image covering the entire space is created.

```rust
struct Rect {
    x0: i64, y0: i64, // lower left
    x1: i64, y1: i64, // upper right
}
```

The committed placement of a Window or Viewport is represented by the same Rect. Its range is `[x0, x1) × [y0, y1)`. Width and height are the differences between the endpoints. Verify that both are positive, and prevent overflow when computing differences or movement deltas. Adjacent rectangles sharing an edge do not overlap.

## Window

When a Toplevel is created, Axial itself issues a `WindowId(u64)` independent of Wayland object IDs. IDs increase monotonically from 1 for the lifetime of the session and are never reused after destruction. Issuing an ID fails if the limit is reached. Remapping the same Toplevel retains its ID.

A Window is placed in World. It does not belong to a particular Viewport: its placement, stacking order, and committed content are shared by all Viewports. Moving adds the same amount to both Rect endpoints. Resizing moves the selected edge. Coordinates inside the SurfaceTree do not change.

- `Window.rect` is the target display area chosen by the WM. Do not recompute Window or Viewport positions based on client Buffer dimensions or response timing.
- New normal Windows default to `initial_size: [50vw, 100vh]`. Send the requested size in the first configure after the initial empty commit. Recheck the launch viewport and size hints when the first buffer arrives. Resolve width and height using the same units and rounding as [WMC `resize`](wmc.md), relative to the launch Viewport at 1:1. Launch and WMC share the same size calculation without subtracting panel reservations. At launch, respect application size limits. Exclude Popups.
- If resizable, align to the grid within size constraints and request the corresponding size with Configure. A fixed-size Window keeps its actual size and aligns its position.
- If the request cannot be met, place the content, accounting for Surface scale and Window Geometry, inside the Rect at its normal scale. Smaller content may leave margins. Do not stretch it to fill them. Keep the [content scale during resize animations](rendering.md#shader--animation).
- Title bar maximization, fullscreen, WMC `resize <target> full`, and a single-window `call` use the same centered grid within the entire target Viewport, including panel reservations. Respect client size constraints and reject impossible placements. Report maximized and fullscreen states separately. Clearing both restores the original Rect. Moving a camera, observing from another Viewport, or changing Seats does not reposition the Window.
- `shortcuts.resize_full` (Mod + F) applies [WMC](wmc.md) `resize <target> full` to the focused Window. The camera stays in place and the Window remains in normal state, ready to swap or resize. Use WMC or the application for explicit maximize and fullscreen requests.
- Allow Mod + Ctrl with arrows or mouse motion, XDG move and WMC `place` while maximized or fullscreen. Preserve state and size and translate the restore Rect by the same delta. Interactive resizing and Swap require a normal Window.
- On minimize, move only the target to the front of the World stacking order and hide it. Mod + Tab restores the most recently minimized Window first across all Seats. WMC and application requests follow the same rule. Repeated requests for an already minimized Window leave the order unchanged.
- New windows, Mod + Tab and WMC `restore` on minimized windows use the [same placement rule](guide/settings.md#placement-on-launch-and-restore) in the invoking Viewport at 1:1. Count only visible windows intersecting its grid area. Keep size, maximization and fullscreen on restore. Translate the normal restore Rect by the same amount. WMC `move` and taskbar activation keep the Window in place and move the camera.

## Viewport and Scale

`Viewport.rect` is the range cut from World in normal mode. Its width and height match the output pixel dimensions after applying the output orientation. For example, a 3840×2160 output rotated by 90° has a 2160×3840 Viewport. This is distinct from Scanout Image memory layout and rotation processing.

- Normally, one World pixel corresponds to one output pixel. System Scale is shared by all of World and is applied when converting application logical dimensions to World pixels. Do not apply another scale factor at output time.
- Do not configure a permanent zoom factor per Viewport. Pressing Mod and zooming with the wheel or zoom keys keep the same World point at the center of the active Viewport, regardless of pointer position. Show the grid and frame on the operated Viewport. Keep the local 1:1 frame centered on screen throughout a pan. Only its size follows the displayed zoom. At the end of the pan, it encloses the area that will be visible after releasing Mod. Panning moves the normal-mode Rect. Releasing Mod returns to 1:1 scale at the moved Rect. Zoom does not change output Buffer dimensions.
- Convert World coordinates to top-left-origin, downward-positive display coordinates as `(x - viewport.x0, viewport.y1 - y)` for edges and `(x - viewport.x0, viewport.y1 - 1 - y)` for integer pixel indices. Wayland Surface-local coordinates retain that convention.
- To preserve precision at distant coordinates, subtract integer World coordinates before converting to floating point. Reject non-finite values and non-positive scales. Cull distant invisible rectangles before converting to f32, and preserve enough precision for visible parts.

## Viewport Central Grid Area

All Viewports share the World grid. Center the largest integer-cell rectangle that fits in a 1:1 Viewport, with its lower-left corner aligned to a World grid intersection. The Viewport's own lower-left corner need not align to a grid line. Camera movement on each axis is an integer multiple of the grid width or height. When centering, choose the placement nearest the target.

On each axis, the remainder is the output dimension modulo the corresponding grid dimension. Split it evenly between left/right or bottom/top. When odd, make the right or top margin one pixel wider. For example, a 120×135 px grid on a 2160×3840 px portrait display leaves 30 px above and below the 18×28-cell area. Margins remain within the Viewport's display range.

## Seat and Layout

Each Viewport determines focus independently. If any Seat assigned to the Viewport has keyboard focus on a Window, Axial draws its focus border in the accent color. Other Windows use the [unfocused border](guide/settings.md#unfocused-border). A single [decoration shader](guide/settings.md#border-and-grid-shaders) handles both states and the color transition between them. The same Window can have different border colors in different Viewports.

Axial draws one border inside each Window. The default width stays at two screen pixels during zoom. The border follows the visible Window during moves and resizes. It stays visible on maximized Windows and disappears in fullscreen. Popups and IME candidates appear above it. Borders do not affect hit testing, Window dimensions or individual Window captures.

Each Viewport determines corners independently of border visibility. Keep a corner square when both of its target edges align with the corresponding edges of the normal Viewport or its centered grid area. A single shared edge is insufficient. Temporary zoom does not change this decision. Maximized Windows follow the same rule. Fullscreen Windows target a radius of zero at every corner. Limit the radius in screen pixels to half the shorter side.

Interpolate the four radii independently in each Viewport. Start with square corners when opening a Window and return to square corners when closing it. When a layout or settings change alters a target radius, continue from its current value. Apply the same radii to the border and content.

Hit-test the target outline. A pointer in a cutout can reach the surface behind it. Preserve existing grabs. Popups, IME candidates, layers and individual Window captures do not inherit the parent clip.

While Mod is held, attach each peer viewport’s name tab to the top left of its outline. If there is no room above, use the bottom right. If both edges are clipped, place the tab inside the visible area. The icon identifies the creator and stays the same when sharing the viewport or reassigning a seat.

The outline, tab and seat name tags share a color. The first viewport uses the theme accent. Rotate the OKLCH hue by the golden angle (about 137.5°) per internal viewport ID. Only for near-neutral themes, give additional viewports enough chroma and a lightness range to distinguish them. Choose light or dark ink for tab text and colored cursor outlines based on luminance.

Draw the first seat assigned to the displayed viewport (seat0 takes priority) with a black standard cursor and a white outline. Everyone sees the same viewport image, so the choice stays independent of the most recent input event. Other standard cursors use the color of their source viewport. Show the seat’s chosen name in a matching tag on projected cursors and on all local cursors when multiple seats operate the same viewport. Prefer the lower right, avoiding screen edges and other tags. Leave the corner nearest the pointer square. Keep the image and hotspot of any custom cursor surface provided by a client.

A Seat tracks its Viewport assignment separately from its focused Window. Each Seat operates at most one Viewport. Multiple Seats may operate the same Viewport, and unassigned Seats and Viewports without a Seat are allowed. Changing an assignment does not initialize the camera. Keep pointer, modifier keys, and in-progress state independent per Seat.

Physical displays and external Buffers use the same Layout, hit testing, and composition. The consumer determines the draw request, destination, and completion notification. The WM creates a temporary Layout from the target Viewport and evaluation time. Draw order is array order. Do not use a Depth Buffer or numeric Layer. Do not introduce Group, Element Registry, or SceneGraph.

## Concurrent Operations Across Seats

Allow simultaneous WM operations on the same Window or Viewport. Do not reserve a target for the Seat operating it. The WM updates Rects in event-loop processing order. Keep target ID, operation mode, edges moved on each axis, and sub-grid movement remainder per Seat.

- Move, pan, and resize apply each delta to the latest committed Rect. For resize, keep the opposite edge fixed at its current position and apply size constraints each time. Do not overwrite changes made by another Seat using the Rect from the start of the operation.
- Maximize, fullscreen, and WMC `call` commit placement when accepted. An in-progress operation uses that Rect as its basis for subsequent input. Preserve Wayland Grab and Serial rules, modal constraints, and WMC revision validation.

## WM and Core Boundary

```rust
fn main() {
    axial_core::run(AxialWm::new());
}

trait WindowManager {
    fn update(
        &mut self,
        desktop: &DesktopView<'_>,
        event: Event,
    ) -> WmResponse;

    fn layout(
        &self,
        desktop: &DesktopView<'_>,
        now: Instant,
    ) -> Layout;
}
```

`update` changes WM-internal state and returns requests for Runtime and Protocol. `layout` generates the current placement without side effects.

```rust
struct WmResponse {
    actions: Vec<Action>,
    input: InputDisposition,
}

enum Action {
    Focus(Option<WindowId>),
    Configure(WindowId, ConfigureRequest),
    Close(WindowId, CloseMode),
    HoldClose(WindowId),
    Redraw,
}

enum InputDisposition {
    Forward,
    Consume,
}
```

These types illustrate design concepts. Exact public API signatures are determined during implementation.

- The WM uses IDs, value types, and read-only Views.
- Do not expose mutable references to Wayland Objects, Vulkan Handles, or Runtime internals.
- WM-internal placement changes do not need to be represented as Commands.
- Construct `DesktopView` for each call. Do not retain it long term.
- Input consumption and forwarding follow WL Grab, Serial, and Seat rules. Keep forwarded press/release events consistent.
- Validate the target ID and state before applying Protocol requests.

The WM is called directly within the same process. An external shell connects as a Wayland client. External processes control Seats through [local sockets](guide/viewport.md#socket-protocol). Both route state changes through the EventLoop.

## Configure

Configure is an asynchronous request. Never block the EventLoop while waiting for a response.

```text
WM commits target Rect → Configure → Client ACK → Buffer Commit → displayed content update
```

Keep ACK distinct from Buffer Commit. Continue using the most recently committed Content until a response arrives. When a new Buffer arrives, do not restart an in-progress interpolation. See [Window](#window) for size handling.

Do not create a Transaction or Timeout Engine to wait for responses from multiple Clients.

## Modifier Keys and Mouse Operations

In operation descriptions, **Mod** means the modifier configured by `shortcuts.mod`. The default `Super` works on either side. Precedence is `--mod`, `AXIAL_MOD`, then YAML. The terminal-launch shortcut `shortcuts.terminal` is configured separately and defaults to **Home + Enter**.

- While Mod is held, keep the pointer position fixed and pan with relative motion without pressing a button. Ctrl moves the focused Window along with the Viewport. Alt resizes. Ctrl + Alt applies both. The wheel can zoom in any of these modes.
- Relative-motion and resize accumulators belong to one operation mode and target Window. Round accumulated mouse motion to the nearest grid step on each axis and carry the remainder into the next input. Animate changes to the target Rect exactly as for arrow keys.
- A mouse Modifier operation ends when its modifier combination changes. Resize sends `resizing=false` and carries neither remainder nor pending size into the next mode.
- A Client's XDG move/resize grab has a separate lifecycle from Modifier operations. Do not interrupt a Client operation when modifiers change during a Grab.
- Modes that move the Viewport and move/resize a Window together advance independent grid accumulators from the same relative-motion sample.

## Closing windows

`shortcuts.close` sends one normal close request on press. With either a shared or a separate binding, `shortcuts.force_close` starts a hold tied to the Seat and the Window focused at keydown. Both default to `Mod+Q`.

After `keyboard.repeat_delay_ms`, issue a warning through the same asynchronous notification service used for settings reloads. Set the force-quit warning to Critical urgency and include the hold duration and action in the summary. Five seconds after the service accepts the warning, run the same operation as [WMC kill](wmc.md). Key repeat may be disabled. Cancel if delivery fails, the user releases the shortcut or presses another key, the target disappears, focus changes or input resets.

## Arrow-Key Operations

Each action combines its exact modifiers in `shortcuts` with the shared direction keys (`left`, `right`, `up`, `down`). No action implicitly adds Shift to another binding. Mouse movement also uses `pan`, `carry` and `resize`. Mouse-only `carry_resize` is independent of directional focus.

| Operation | Setting | Default modifiers |
|---|---|---|
| Move the Viewport | `pan` | Mod |
| Move to a boundary | `pan_boundary` | Mod + Shift |
| Move the Window with the Viewport | `carry` | Mod + Ctrl |
| Move to a neighbor, align corners or swap regions | `swap` | Mod + Ctrl + Shift |
| Resize | `resize` | Mod + Alt |
| Resize to a boundary | `resize_boundary` | Mod + Alt + Shift |
| Directional focus | `focus` | Mod + Ctrl + Alt |
| Directional focus excluding fully hidden Windows | `focus_visible` | Mod + Ctrl + Alt + Shift |

- On each Seat, an arrow key acts once immediately on press. Holding it repeats using the configured delay and rate. Modifier changes to Ctrl, Alt, or Shift alone do not trigger an operation. The next press or repeat uses the new combination.
- Horizontal and vertical axes are independent, and diagonal movement is allowed. If both directions on one axis are held, the most recently pressed direction takes priority. Releasing it resumes the still-held opposite direction.
- Releasing Mod stops operations and repeats on both axes. For bindings without Mod, releasing the last modifier ends the gesture. An arrow key consumed by the WM is not forwarded to the Client after Mod is released until that key is released. The WM also consumes its release event.

Boundary-based panning compares the edges on the side of travel. Resize searches both edges of each candidate from the moving edge. Candidates are non-minimized normal Windows and visible Viewports with positive overlap on the perpendicular axis. Exclude the target itself. Resize also considers the current Viewport. Choose the nearest boundary in the direction of travel and round outward to a grid unit. If no candidate exists, leave state unchanged. Grid-unit panning and combined movement use one grid unit. Resize uses the next grid line.

Arrow keys, mouse gestures and client-initiated interactive resizing keep each dimension at least one grid cell wide or high. Honor larger client minima and leave an axis unchanged if its client maximum is smaller than one cell.

Keyboard resize treats horizontal and vertical axes independently and fixes the opposite edge on each axis. Pressing down while holding up shrinks with the lower edge fixed. Pressing up after down shrinks with the upper edge fixed. Left and right work the same way. On each axis, the first successful expansion chooses the moving edge, which remains selected until Mod is released. Switching Alt or Shift does not clear it. The reverse direction shrinks that same edge. Size-constraint clamping does not change the held edge. An expansion rejected by size constraints neither selects an edge nor changes geometry. There is no Esc cancellation for resize.

### Swap

**Mod + Ctrl + Shift + Arrow** moves or swaps the focused normal Window. Each press or repeat uses the target Rects in the World. Exclude minimized, maximized and fullscreen Windows. Include Windows outside the Viewport and ignore Viewport boundaries.

A Window ahead must overlap the focused Window’s vertical span for a horizontal move, or its horizontal span for a vertical move, by a positive length. A single shared corner does not count as a shared edge. Apply only the first matching rule.

1. **The focused Window overlaps another Window.** Move only the focused Window in the requested direction. Skip narrow gaps and stop at the first grid position where the whole Window fits without overlapping another normal Window.
2. **The leading edge touches a neighbor.** Try to swap with the adjacent region. If the swap fails, stay in place.
3. **There is a gap ahead.** Move until the leading edge touches the first Window ahead. Check for a swap on the next input.
4. **There is no Window ahead.** Align the leading edge, then the trailing edge, with the leading edge of a Window touching the moving Window’s side. From a single shared corner, sliding along either adjoining side stops at the first alignment of the near or far edges. Keep the boundaries between neighboring Windows in the same row or column. Stay in place if there is no candidate.

When closing a gap or aligning corners, stop at the last grid line before crossing an off-grid edge.

**Swap region.** Extend a rectangle from the leading edge of the focused Window, keeping the length of that edge fixed. Choose the first rectangle whose four sides are fully covered by edges of Windows inside it and whose perimeter cuts through no Window. Several Windows may form one side. Interior gaps are allowed. Advance the focused Window by the depth of the region. Move all Windows inside back by the width of the focused Window (height for vertical moves). Both distances must be whole grid steps. Preserve sizes, relative positions within the group, stacking order and focus.

**Example.** Place A to the right of B. Place C, the same size as A, directly above B with their left edges aligned. Press Right three times on C. It aligns with B’s right edge, moves directly above A, then touches A at a single corner. Pressing Down immediately after the second step swaps C and A.

```text
┌───┐                 ┌───┐                 ┌───┐                 ┌───┐
│ C │                 │ C │                 │ C │                 │ C │
├───┴───┬───┐     ┌───┴───┼───┐     ┌───────┼───┤     ┌───────┬───┼───┘
│   B   │ A │  →  │   B   │ A │  →  │   B   │ A │  →  │   B   │ A │
└───────┴───┘     └───────┴───┘     └───────┴───┘     └───────┴───┘
```

After moving or swapping, apply the [directional focus](#directional-focus) visibility rules to the new Rect of the focused Window.

### Directional Focus

1. Candidates are non-minimized normal Windows whose centers lie in the requested half-plane from the focused Window's center, or the Viewport center when nothing is focused. Include Windows outside the Viewport.
2. For the operation that excludes fully hidden Windows, exclude a candidate only when the union of Rects of all frontmost, non-minimized Windows covers its entire Rect. Use committed World Rects and stacking order. Do not inspect opacity or rendered pixels.
3. Prefer candidates with positive overlap on the perpendicular axis, then sort by distance to the edge in the direction of travel, center distance on the perpendicular axis, front-to-back order, and ascending Window ID.
4. For either operation, preserve the Window's position and size. Move the Viewport by the fewest grid steps on each axis that fit the entire target Rect in the 1:1 view shown after releasing Mod. Leave each axis unchanged if the target already fits on it.
5. If the Window's size or grid alignment prevents showing both edges on an axis, prioritize the requested edge on the axis of travel and center the Window as closely as possible on the perpendicular axis. Limit movement to the World bounds.

Clicking to change focus, selecting a taskbar entry, and running WMC `move` use the same visibility rule. With no direction, maximize the visible span on each axis and choose the shortest movement among equivalent positions. Only the operating Seat’s Viewport moves.

A left button press raises and focuses the Window immediately. To keep pointer coordinates stable through a click or drag, adjust the Viewport only after delivering that Seat’s last button release to the application. If the newly focused Window still has focus, use its current Rect. Directional keys and WMC adjust the Viewport immediately.
