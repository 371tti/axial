# Axial Implementation Tasks

このフォルダでRendering Architectureに沿った実装作業を管理する。設計の正本は [`plans/full/Rendering-Architecture.md`](../plans/full/Rendering-Architecture.md)、検証条件の正本は [`plans/full/Rendering-Validation-and-Benchmark.md`](../plans/full/Rendering-Validation-and-Benchmark.md)。

## Task board

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T001](T001-phase-0-self-test.md) | Phase 0用feature-gated CLI self-testとGPU Readback比較 | In progress | — |
| [T002](T002-phase-0-hardware-matrix.md) | RTX 4070 SUPER / 4K 2出力の必須Matrixと性能Baselineを実機検証 | Pending | T001 |
| [T003](T003-phase-0-root-cause.md) | Readback・同期・Presentationの証拠に基づく描画異常の修正 | In progress | T001 |
| [T004](T004-phase-1-resource-lifetime.md) | Phase 1: Device/Queue共有、Timeline同期、Buffer所有権と寿命 | Pending | Phase 0 gate |
| [T005](T005-phase-2-scheduling.md) | Phase 2: Output別Event-driven schedulingとbounded backpressure | Pending | T004 |
| [T006](T006-phase-3-atomic-kms.md) | Phase 3: DRM Atomic KMS Presentation Backend | Pending | T004, T005 |
| [T007](T007-phase-4-client-buffers.md) | Phase 4: Client DMA-BUF importと明示同期 | Pending | T006 |
| [T008](T008-phase-5-optimization.md) | Phase 5: Damage、Culling、Cursor、Scanout最適化 | Pending | T006, T007 |

## 運用ルール

- 実装前に対象タスクの範囲と受け入れ条件を読む。
- 作業中はStatusと検証記録を更新する。完了には受け入れ条件を裏付ける実測またはコマンド結果を記録する。
- Phase 0では現行描画経路の観測を優先し、未検証の同期・Presentation変更で異常を覆い隠さない。
- 実機でしか確認できない条件は、ソフトウェア検証と混ぜずPendingのまま記録する。
- 各Taskは必要な範囲だけ変更し、無関係な設計の先行実装をしない。
