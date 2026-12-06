# T003 — Phase 0 Root Cause and Correction

**Status:** Pending  
**Plan:** [Architecture Phase 0](../plans/full/Rendering-Architecture.md#phase-0-correctness-and-baseline), [Validation Protocol §1.3](../plans/full/Rendering-Validation-and-Benchmark.md#13-additional-isolation-runs)

## Goal

ReadbackとPresentation/同期の記録を用いて描画破損の発生段階を確定し、確認できた根本原因だけを修正する。

## Acceptance criteria

- 少なくとも再現条件・正常条件を記録し、追加切り分けでは原則1変数ずつ変更する。
- Shader出力、Presentation Image、実画面のどの境界で破損が生じるか証拠を示す。
- Semaphore/Fence/Present wait、Image extent/transform、Format/row pitch、出力別Device/Queueなどの候補を観測で除外または確認する。
- 修正は対応する不変条件を明記し、該当するSelf-Testと再現条件で再検証する。
- 根本原因未確認のままDriver Bug扱い、またはBackend全面移行で隠蔽しない。

## Progress log

- 2026-12-07: 調査候補は複数残っており、現時点で根本原因は未確定。
