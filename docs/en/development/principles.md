# Design principles

[Code map](map.md) · [Architecture](architecture.md)

Several displays can show the same window while different people operate it. This determines where state belongs and when a change takes effect.

## Scope of shared state

Consider a browser visible on a local monitor and a remote display. Zooming the remote viewport changes only the remote view. Moving the browser changes both views.

| State | Owner | Two simultaneous seats |
|---|---|---|
| Window position, size and stacking order | World | Each operation applies its delta to the latest rectangle of the same window. |
| Camera position and zoom | Viewport | Changes affect both operators only when they share a viewport. |
| Focus, held keys and movement remainder | Seat | Each operator retains their own inputs and fractions of a grid cell. |

When one seat finishes resizing, another may still be resizing the same window. The [WM](../../../crates/axial-wm/src/lib.rs) tracks each seat and clears `resizing` for the application when the last operation ends. [Coordinates and hit testing](wm.md)

## Entry points and placement rules

[WMC](../../../src/runtime/management.rs) and [Control](../../../src/runtime/control.rs) use the same minimum widths and rounding for `call #1 | #2`. WMC passes the revision of the preview the user saw. Control checks access and any target generation and executes without a preview.

Both paths call `execute_command`. [Command resolution](../../../crates/axial-management/src/command/mod.rs) produces a plan, the WM applies it, and Runtime notifies the applications. To expose an existing operation through another API, authorize the caller and convert the arguments at the boundary. Changes to placement rules belong in the shared implementation.

## Ordering and coalescing

- **Input and protocol requests** retain their order. A press and release within a single frame both matter.
- **Redraw requests** coalesce per output. Even if intermediate images were skipped, [damage](rendering.md) starts at the revision last written to that destination. Another output’s completion cannot advance this baseline.
- **Periodic statistics** can skip samples for a slow reader. The event loop passes a sample through a bounded queue to the [WMC reply thread](../../../src/runtime/management.rs), which aggregates and writes it. A full queue drops that interval’s sample.

## Publication and resource lifetime

Locking the screen may revoke permission to deliver a capture already in progress. The GPU can still be writing its buffer, or KMS may still be reading it.

The [event loop](../../../src/runtime.rs) applies session changes and processes [in-flight frames](../../../src/runtime/presentation.rs) before reconfiguring outputs and composing again. Current permissions govern delivery. Buffer reuse depends on [completion by the last consumer](buffers.md).
