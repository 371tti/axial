# T006 — Phase 3 Atomic KMS

**Status:** Pending  
**Plan:** [Architecture Phase 3](../plans/full/Rendering-Architecture.md#phase-3-atomic-kms), [Backend Migration Gate](../plans/full/Rendering-Architecture.md#117-backend-migration-and-retirement-criteria)

## Scope

DRM Atomic KMS、Scanout Buffer Pool、DMA-BUF Export、DRM Framebuffer、明示的Buffer Ownership、IN_FENCE_FD / OUT_FENCE_PTR、Page Flip Event、Session Management、Hotplugを実装する。

## Gate

Atomic KMSはWSIと並行する移行Backendとして検証する。既定Backend化とWSI削除はArchitecture §11.7の安定性、異常系、性能条件を満たすまで行わない。
