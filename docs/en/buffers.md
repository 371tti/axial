# Client Buffers and GPU Synchronization

[日本語](../jp/buffers.md)

[Architecture](architecture.md) · [Committing Surface state](wayland.md#committing-surface-state) · [Rendering](rendering.md) · [Scanout](outputs.md#double-buffering)

## Buffer Import

### Per-commit buffer release

The [standard build](../../packaging/patches/smithay-compositor.patch) advertises `wl_compositor` v7. Calling `wl_compositor.release` leaves existing surfaces and regions alive.

`wl_surface.get_release` applies to the last buffer attached for the next commit. A client can request several callbacks before or after attaching the buffer. A commit that keeps the previous buffer without a new attachment, or whose final attachment is NULL, raises `wl_surface.error.no_buffer`.

- Each request receives one `wl_callback.done(0)` when the SHM or single-pixel copy finishes, or when the last surface or rendering operation releases that commit’s DMA-BUF texture. An explicit sync release point follows the same lifetime.
- A committed update on a synchronized subsurface also gets its notification if it is superseded before being applied. Destroying the surface discards uncommitted requests silently. Destroying a `wl_buffer` or surface while its image is in use leaves the callback pending until that use ends.
- `wl_buffer.release` tracks the shared buffer under implicit synchronization. When several commits refer to the same storage, clients must wait for every use to end before overwriting it.

### Linux DMA-BUF

Advertise only Fourcc and DRM Modifier pairs that can be imported as Vulkan Sampled Images. Validate dimensions, Planes, Offsets, and Strides received from clients, and duplicate the FDs for import. Do not transfer DMA-BUF contents through the CPU. Distinguish synchronization for waiting on rendering completion from transfer of external ownership.

Support single-plane AR24 and XR24. Notify successful `wl_buffer` creation only after Vulkan import succeeds, and reuse the Image when the same Buffer is attached again. During rendering, obtain the sync file indicating DMA-BUF write completion and wait for it on the GPU using a temporary Vulkan Semaphore. Acquire Queue Family ownership from FOREIGN and return it to FOREIGN after sampling.

Committed Surfaces and in-progress Submissions share Textures. Retain the corresponding Buffer's usage right until its last reference is gone. Do not release early or twice for uncommitted Attach, re-Attach, multiple Surfaces, or client disconnect. Track usage rights per `wl_buffer`. Clients must not overwrite the same memory through another alias before Release.

### Explicit Sync

[linux-drm-syncobj-v1](https://wayland.app/protocols/linux-drm-syncobj-v1) is advertised after verifying timeline import, eventfd registration, signaling and notification on the selected GPU’s render node. Acquire notifications unblock Smithay transactions, applying synchronized subsurfaces together.

- For a Surface using explicit synchronization, WL commits the acquire and release points with each non-null DMA-BUF attachment. Reject unsupported buffers and invalid points with protocol errors. Keep implicit synchronization for Surfaces that do not opt in.
- Defer reads until acquire completes without blocking input or rendering for other clients. Avoid a second implicit wait for the same explicit attachment. Preserve Vulkan memory dependencies and external ownership transfers.
- Track release per commit. Signal once after all future uses are ruled out and the last GPU use completes, including all outputs and captures. A discarded update that was never read can be released before acquire. Decide KMS scanout buffer reuse independently of client image release.

### SHM

Core retains the current Texture for each Surface. Renderer manages Texture Images, Staging, and Upload state.

Do not introduce Frame, FrameStream, FramePolicy, or Content Registry.

```text
Client SHM
    → CPU Copy into Renderer-owned Staging
    → GPU Upload
    → Sampled Image
```

When a new SHM Buffer is committed, copy client memory into Renderer-owned Staging. Core connects WL's read operation to Renderer Staging allocation.

- Use Smithay's SHM reading mechanism and validate Format, Extent, Stride, Offset, and memory range.
- Initially support ARGB8888 / XRGB8888 formats.
- An SHM pool may store multiple images. Limit the valid pixels copied to 64 MiB per image and total queued copies to 128 MiB. These limits are distinct from the total pool size.
- Remove single-pixel buffers from the tracking table on either `wl_buffer.destroy` or disconnect. A copy already in progress retains its pixel until it finishes.
- Reuse an exclusively owned SHM image of the same size and format when partial damage is known. If a GPU submission or another consumer such as a closing animation still holds the image, initialize a new image in full.
- For a single changed rectangle and an exclusively owned pending upload, overwrite an exact match in staging. Append a disjoint rectangle if both the byte and rectangle limits permit it. Otherwise repack the combined regions from the latest SHM buffer. Keep a pending initial upload complete and record only the current change in composition history. [Copy measurements](damage-benchmarks.md#avoided-work)
- Pack all disjoint rectangles into a single staging buffer in one protected SHM access. Pass the corresponding offsets and extents in the same order in one GPU copy command. Even when a new image needs full initialization, keep known damage for composition.
- Re-attaching the same `wl_buffer` is also new Content. Do not skip copying based on matching IDs alone.
- A Commit without a new Buffer Attach preserves existing copied Content and applies the committed Surface State.
- When a NULL Buffer Attach is committed, remove the Content.
- WL processes Buffer Release once it is certain that client memory will not be referenced again. Account for uncommitted state and use across multiple Surfaces. Do not ignore remaining uses of the same Buffer.
- The lifetime of a copied Texture is independent of the `wl_buffer` lifetime.

Treat Textures as logically immutable and replace references when updating them. GPU allocations may be reused after actual use completes.

Include GPU Upload in the first Submission that renders the Texture. Do not maintain a separate Upload Job Queue. An unused Texture replaced before rendering may be discarded.

The submission retains textures and staging buffers still in use by the GPU. The renderer keeps at most one spare allocation of up to 4 MiB from completed uploads or staging buffers replaced before submission. The spare counts towards the renderer memory limit.

The next upload takes ownership of the spare if it fits. Otherwise the Renderer frees the spare and allocates the requested size. Writes, transfers and statistics cover only the prefix used for the current upload. For non-coherent memory, extend the flush to the next `nonCoherentAtomSize` boundary or the end of the allocation.

## Resource Limits

Set finite limits for Buffer Extents, per-client Surface / Buffer / Protocol Resource counts, pending Frame Callbacks, Staging Memory, and GPU Memory.

- Limit actual aggregate usage, including Current, Pending, and InFlight, not only individual sizes.
- Limit renderer-owned allocations to 1 GiB in total. Account for DMA-BUFs already allocated by clients or outputs separately, limiting imports to half of each Vulkan memory heap. Both categories respect the device limits on individual allocation size and total allocation count.
- Handle integer overflow during calculations and allocation failure.
- On limit exceeded, do not retain pending requests without bound. Use the relevant Protocol error handling or disconnect the Client.
- Do not introduce a generic Backpressure / Admission Engine.

## GPU Synchronization and Lifetime

Renderer maintains a single InFlight Submission.

```rust
struct Submission {
    // Fence, CommandBuffer, Descriptor and execution resources
    resources: Vec<ResourceRef>,
}
```

- Retain Texture, Staging, Pipeline, Descriptor, Target, and other resources used by the GPU until completion.
- Ensure logical state changes do not alter rendering inputs that have already been submitted.
- Confirm GPU Completion from Fence state.
- After a successful submission, a dedicated thread waits on its Fence, sends the result and wakes the EventLoop through eventfd. It sleeps between submissions. Only the renderer consumes results and retires resources. A timeout never establishes completion.
- Do not block the EventLoop while waiting for GPU Completion.
- Reuse Command Buffers, Descriptors, and temporary memory after GPU completion.

Specify Barriers explicitly for each fixed path.

```text
Host Write → Upload / Transfer Write → Shader Read
External Target Acquire → Color Attachment
Color Attachment → External Target Release
```

Flush non-coherent Host Memory as required. Handle Image Layout, required access synchronization, and external Queue Family Ownership according to Vulkan and the target Driver's contract.

Do not omit Memory Dependencies because there is only one InFlight Submission or because a Fence completed.

GPU Completion and the end of KMS use are independent conditions.

Do not introduce a generic AccessState Engine, multiple Queues, Timeline Scheduler, or resource release based on a fixed frame count.
