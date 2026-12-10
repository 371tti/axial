# T005 — Phase 2 Asynchronous Scheduling

**Status:** Pending  
**Plan:** [Architecture Phase 2](../plans/full/Rendering-Architecture.md#phase-2-asynchronous-scheduling), Sections 9–10

## Scope

- Scene Generationと軽量Snapshot。
- Output別Event-driven Scheduling。
- Bounded Frames in Flight、Backpressure、最新状態への描画要求統合。
- GPU完了とPresentation完了を独立したイベントとして扱う。

## Gate

Phase 1の所有権・寿命モデルを検証してから開始する。
