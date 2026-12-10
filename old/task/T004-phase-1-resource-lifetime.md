# T004 — Phase 1 GPU Resource Architecture

**Status:** Pending  
**Plan:** [Architecture Phase 1](../plans/full/Rendering-Architecture.md#phase-1-gpu-resource-architecture), Sections 5–8

## Scope

- Physical DeviceにつきLogical Deviceを1つにする。
- Atomic KMS用Render Queueと移行期間のWSI Queue選択を計画に従って行う。
- Timeline Semaphore / Synchronization2、Frame Slot、Persistent Mapping、Deferred Destructionを導入する。
- Output / Frame Slot / Scanout Bufferの所有権と使用完了条件を独立管理する。
- 無期限waitと安全性を欠くBuffer再利用を除く。

## Gate

Phase 0の正確性Gateと必要な実機検証が完了するまで開始しない。
