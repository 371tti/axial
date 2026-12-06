# T002 — Phase 0 Hardware Matrix

**Status:** Pending  
**Plan:** [Validation Protocol §1](../plans/full/Rendering-Validation-and-Benchmark.md#1-phase-0-validation-scope)

## Goal

RTX 4070 SUPERと対象の4Kディスプレイ2台で、T01–T10、指定された通常Scene代表操作、VT / Session、30分以上のT10連続描画を記録する。

## Acceptance criteria

- 対応する必須CaseすべてでF12静止/連続表示、GPU Readback、Validation、Synchronization Validationを確認。
- DSC状態をCaseごとにEnabled / Disabled / Unknownで記録する。
- 実画面の縞、複製、ちらつき、Rotation、Pixel欠落・反復、Frame混在、意図しないTearingを確認。
- Driver / Modeが原因という結論は独立した対照条件で裏付ける。
- 各RunのJSON Reportと、実画面・Kernel・Driver情報を関連づけて記録する。

## Execution dependency

T001のSelf-Testが実機で起動し、Readbackと終了処理を報告できるようになってから開始する。人の目での実画面確認が必要な項目は機械判定と区別する。

## Progress log

- 2026-12-07: 実機試験は未実施。ユーザー提供の過去写真と`docs/workarounds.md`の記録は既知の観測として扱い、合格証拠にはしない。
