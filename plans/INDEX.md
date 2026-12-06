# Plans Index

このディレクトリにある計画書の目次と、設計を読むときの参照先をまとめる。

## Documents

| Document | Purpose | State |
|---|---|---|
| [Rendering Architecture](full/Rendering-Architecture.md) | Axialの描画基盤を再設計するための目標アーキテクチャ、同期・所有権モデル、実装フェーズ | 計画。全機能が実装済みという意味ではない |
| [Rendering Validation and Benchmark Protocol](full/Rendering-Validation-and-Benchmark.md) | Phase 0 Test Matrix、Readback比較規約、性能Baselineの計測・集計手順 | Rendering Architectureの検証プロトコル |

計画書を追加したら、この表と関連項目を更新する。

## Rendering Architecture: chapter index

| Section | 内容 |
|---|---|
| [1. Objective](full/Rendering-Architecture.md#1-objective) | 目標、優先事項、同期を排除せず必要な待機だけに限定する方針 |
| [2. Architectural Principles](full/Rendering-Architecture.md#2-architectural-principles) | 所有権優先、非同期、最新状態優先、上限付きPipeline、Hardware First、最小限の抽象化 |
| [3. Overall Architecture](full/Rendering-Architecture.md#3-overall-architecture) | Core / Scheduler / Renderer / Presentationの責務境界 |
| [4. Execution Model](full/Rendering-Architecture.md#4-execution-model) | CPU・GPU・Displayの並行動作、Event Loop、Thread構成 |
| [5. GPU Device Architecture](full/Rendering-Architecture.md#5-gpu-device-architecture) | Physical Device単位のLogical Device共有とQueue方針 |
| [6. Synchronization Model](full/Rendering-Architecture.md#6-synchronization-model) | 同期領域、Timeline Semaphore、Synchronization2、外部同期、待機制約 |
| [7. Resource Ownership and Lifetime](full/Rendering-Architecture.md#7-resource-ownership-and-lifetime) | リソースの利用者・寿命、遅延破棄、Rustでの状態表現 |
| [8. Frame and Buffer Architecture](full/Rendering-Architecture.md#8-frame-and-buffer-architecture) | Frame SlotとScanout Bufferの分離、Buffer Pool、所有状態、Backpressure |
| [9. Scene Architecture](full/Rendering-Architecture.md#9-scene-architecture) | GPUリソースから独立した論理Scene、Snapshot、Generation |
| [10. Frame Scheduling](full/Rendering-Architecture.md#10-frame-scheduling) | Event-driven描画、Output別Scheduling、Deadline、VRR、Multi-Output |
| [11. Presentation Architecture](full/Rendering-Architecture.md#11-presentation-architecture) | DRM Atomic KMSを主経路、Vulkan Direct Displayを移行用Backendとする設計。採用・削除条件は[11.7](full/Rendering-Architecture.md#117-backend-migration-and-retirement-criteria) |
| [12. GPU Rendering Pipeline](full/Rendering-Architecture.md#12-gpu-rendering-pipeline) | Compute Composition、Imageへの直接描画、複数の描画経路 |
| [13. Memory and Buffer Management](full/Rendering-Architecture.md#13-memory-and-buffer-management) | Persistent Mapping、Upload領域、Memory Allocation、DMA-BUF、Scanout Format/Modifier |
| [14. Client Buffer Synchronization](full/Rendering-Architecture.md#14-client-buffer-synchronization) | Wayland ClientのAcquire/Release、Composition、Direct Scanout、Implicit Sync fallback |
| [15. Rendering Optimization](full/Rendering-Architecture.md#15-rendering-optimization) | Damage、Buffer Age、Culling、Tile、Descriptor、Cursor、Direct Scanout、Overlay |
| [16. Multi-GPU Architecture](full/Rendering-Architecture.md#16-multi-gpu-architecture) | Outputを駆動するGPUでの描画、GPU間DMA-BUFとfallback |
| [17. Fault Tolerance](full/Rendering-Architecture.md#17-fault-tolerance) | 障害範囲、Timeout、Output/Device Recovery、VT、Watchdog |
| [18. Performance and Diagnostics](full/Rendering-Architecture.md#18-performance-and-diagnostics) | Metrics、Tracing、切り分け用Debug Controls、正確性の検証 |
| [19. Capability-Based Configuration](full/Rendering-Architecture.md#19-capability-based-configuration) | [必須機能](full/Rendering-Architecture.md#191-core-required)、[Atomic KMS要件](full/Rendering-Architecture.md#192-atomic-kms-backend-required)、[Optional機能のfallback](full/Rendering-Architecture.md#193-optional-features-and-fallbacks) |
| [20. Implementation Strategy](full/Rendering-Architecture.md#20-implementation-strategy) | Phase 0の現状検証からPhase 6の高度な最適化までの順序 |
| [21. Technology Selection](full/Rendering-Architecture.md#21-technology-selection) | Rust、Vulkan、Slang、DRM/KMSなどの技術選定 |
| [22. Architectural Invariants](full/Rendering-Architecture.md#22-architectural-invariants) | 所有権、同期、最新状態、待機、性能に関する不変条件 |
| [23. Final Architecture](full/Rendering-Architecture.md#23-final-architecture) | 目標とする最終的なデータフロー |
| [References](full/Rendering-Architecture.md#references) | Vulkan、DRM/KMS、Wayland同期の参照資料 |

## Quick navigation by task

- **現在の描画破損・同期調査:** [Phase 0](full/Rendering-Architecture.md#phase-0-correctness-and-baseline)、[同期モデル](full/Rendering-Architecture.md#6-synchronization-model)、[WSI同期](full/Rendering-Architecture.md#116-vulkan-direct-display-backend)、[診断機能](full/Rendering-Architecture.md#183-debug-controls)
- **Phase 0検証・Readback・性能測定:** [検証プロトコル](full/Rendering-Validation-and-Benchmark.md)、[必須Test Matrix](full/Rendering-Validation-and-Benchmark.md#11-required-test-matrix)、[Readback比較](full/Rendering-Validation-and-Benchmark.md#2-readback-comparison)、[CLI Self-Test](full/Rendering-Validation-and-Benchmark.md#15-feature-gated-cli-self-test)、[性能Baseline](full/Rendering-Validation-and-Benchmark.md#3-performance-baseline)
- **Bufferをいつ再利用・解放できるか:** [Resource Lifetime](full/Rendering-Architecture.md#7-resource-ownership-and-lifetime)、[Scanout Ownership](full/Rendering-Architecture.md#83-scanout-ownership)、[Client Buffer Sync](full/Rendering-Architecture.md#14-client-buffer-synchronization)
- **画面更新をいつ描画・提出するか:** [Frame Scheduling](full/Rendering-Architecture.md#10-frame-scheduling)、[Presentation Sync](full/Rendering-Architecture.md#114-explicit-presentation-synchronization)
- **Vulkan WSIからDRM Atomic KMSへ移行するか:** [Presentation Architecture](full/Rendering-Architecture.md#11-presentation-architecture)、[移行・削除基準](full/Rendering-Architecture.md#117-backend-migration-and-retirement-criteria)、[Implementation Strategy](full/Rendering-Architecture.md#20-implementation-strategy)
- **性能改善を検討する:** [Rendering Optimization](full/Rendering-Architecture.md#15-rendering-optimization)、[Metrics and Tracing](full/Rendering-Architecture.md#18-performance-and-diagnostics)

## Decisions incorporated

以下はRendering Architectureの所有者回答を反映した設計判断。

1. Phase 0はRTX 4070 SUPERと2台の4K出力を基準とし、主要な2画面構成T10で30分以上の連続試験を行う。
2. Vulkan 1.3、Timeline Semaphore、Synchronization2などをCore Requiredとし、不足時は起動を中止する。Atomic KMS要件とOptional機能のfallbackはSection 19に分類した。
3. Atomic KMSでは単一Render Queue、WSIでは全OutputのPresent対応状況に応じて共通Queueから複数Present Queueの順に選ぶ。Queue Family間のSwapchain共有は初期段階ではConcurrent Sharingを優先する。
4. GPU完了通知はDeviceごとのCompletion WorkerからCompletion Queueとeventfdを通じてMain Event Loopへ送る。Worker待機Timeoutは初期値5ms、Idle Pollingは行わない。
5. Page Flip EventをCommit完了の標準通知とし、OUT_FENCE_PTRは補助に使う。通知欠落時に完了を確定できなければBufferをQuarantineし、再利用しない。
6. 初期値はOutputごとにScanout Buffer 3枚、Frame Slot 2個、通常1/max2 GPU Frames in Flight。Device全体の上限は2、CRTCごとのPending Presentationは1、Ready FrameはOutputごとに最大1とする。Active ScanoutはPendingに含めない。
7. Atomic KMSの機能、8時間安定性、異常系、性能回帰基準を満たしたら既定Backendにする。14日以上の通常使用後、WSI固有の互換性上の利点がなければWSIを削除する。Fallbackは起動時のみとする。
8. Phase 0は全組み合わせの総当たりを行わず、T01–T10の必須Test Matrixと指定された代表操作ケースで検証する。DSC状態は各Caseで記録し、30Hzだけから無効と判断しない。
9. F12のReference ImageはGPUと独立したCPU実装で生成する。ReadbackはSDR / sRGBのRGBA8 Canonical表現へ正規化し、基本診断パターンはPixel単位で完全一致を要求する。実ディスプレイの目視確認はReadback比較と分ける。
10. 性能BaselineはRelease Buildで測り、15秒Warm-up、60秒計測、5回反復を初期値とする。Nearest Rankで各Runのp95を算出し、その中央値を代表値とする。Raw MeasurementはJSONまたはCSVで保存する。
11. 修正の反復確認用CLIはCargo Feature `debug-test`で有効にし、デフォルトBuildから診断専用コードを除外する。通常の描画・Presentation経路を使い、JSON Reportと終了コードを返す。

## Answered design questions

以下の3点は回答を反映し、詳細を[Rendering Validation and Benchmark Protocol](full/Rendering-Validation-and-Benchmark.md)に記載した。

1. Phase 0のTest MatrixとDSC記録方法。
2. F12 Reference Image、Canonical Pixel Format、Color Spaceおよび比較許容差。
3. 性能計測時間、反復数、Percentile、Run集計および保存形式。
4. Agentから再実行できるFeature-Gated CLI Self-Testの実行・Report・終了コード。

## Reading notes

- 文書は目標アーキテクチャと段階的なロードマップを一つにまとめている。Phase 0〜6は実装順の提案であり、セクション順に全機能を一度に実装する計画ではない。
- 現在の不具合を大規模な移行で覆い隠さず、Phase 0で現状の描画・同期・Presentationを測定してから変更する。
- 実装判断では、GPU完了、表示切り替え完了、旧Scanout Buffer解放、Wayland Client Buffer Releaseをそれぞれ独立した完了条件として扱う。
- 最適化（Damage、Tile、Overlay、複数Queue、Multi-GPUなど）は、正確性と測定結果を確認した後の段階に置かれている。
