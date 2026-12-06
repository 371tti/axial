# T007 — Phase 4 Client Buffer Integration

**Status:** Pending  
**Plan:** [Architecture Phase 4](../plans/full/Rendering-Architecture.md#phase-4-client-buffer-integration), Section 14

## Scope

DMA-BUF Import、Client Buffer Lifetime、linux-drm-syncobj-v1、必要なImplicit Sync fallback、Import Cache、Format / Modifier negotiationを実装する。正確なClient Buffer Release条件を守る。

## Gate

Presentation側のBuffer OwnershipとGPU同期が安定してから開始する。
