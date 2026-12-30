# Image import and reuse

[日本語](../../jp/development/buffers.md) · [Contents](../index.md)

Destroying a `wl_buffer` can leave submitted work reading its pixels. Before reusing memory, identify **every remaining reader of that allocation**.

| Storage | Last use |
|---|---|
| Client SHM or single pixel | Required pixels have been copied. Account for other pending uses too. |
| Client DMA-BUF | No surface or job retains the image and final GPU use across all outputs and captures has completed. |
| Renderer staging, textures and commands | Dropped before submission or released after the submission fence completes. |
| [Scanout buffer](outputs.md) | Both GPU and KMS have finished using it. |

[`get_release`](../api/wayland.md) and explicit release points apply per commit. Release even a synchronized child update replaced before parent application. Destroying a surface before commit leaves no committed request to notify. Implicit `wl_buffer.release` operates per buffer. Aliases of one allocation must all finish before reuse.

## Partial SHM updates

[WL](../../../crates/axial-wl/src/wayland/shm.rs) validates format, dimensions, stride, offset and memory bounds. The runtime connects the read to [renderer staging](../../../crates/axial-renderer/src/resource.rs). Reattaching the same ID supplies new content. No attachment keeps the current image. A null attachment removes it.

Overwrite an image only with matching GPU, format and extent, known damage and exclusive ownership. If a closing animation retains the old image, initialize a fresh one in full. Upload in the first submission that draws the image so replaced images need no upload.

For an unsent upload, replace rows inside one existing rectangle only after a successful read. Append disjoint rectangles if capacity permits. Otherwise repack into separate storage and swap on success. A failed read must preserve the previous pixels and generation.

## DMA-BUF waits and ownership

Validate the advertised format and modifier pair, plane and dimensions. Report success only after Vulkan imports a duplicated FD. Reattachment may reuse the image, but readiness must be checked again.

- **Implicit sync** uses a zero-timeout poll just before submission. Check `POLLIN` for reading and `POLLOUT` for a capture destination. For pending work, import a sync file into a temporary Vulkan semaphore and wait on the GPU.
- **[Explicit sync](../../../crates/axial-wl/src/wayland/syncobj.rs)** requires a render-node probe for timeline import, notification and signaling. Check acquire at commit. If pending or unsubmitted, an eventfd later unblocks that Smithay transaction. An unread, discarded update may release before acquire.

Skip implicit waits for explicit sync. Both paths still require Vulkan memory dependencies and external ownership transfers. Acquire from FOREIGN before sampling and release back to FOREIGN afterward.

## Completion and budgets

The [fence waiter](../../../crates/axial-renderer/src/completion.rs) sends the result before waking the event loop via eventfd. Only the rendering side reclaims resources. A timeout cannot establish completion.

Renderer allocations including spare staging share a 1 GiB budget. Imported images have a separate limit of half of each Vulkan heap. Single-allocation size and allocation count limits apply to both.
