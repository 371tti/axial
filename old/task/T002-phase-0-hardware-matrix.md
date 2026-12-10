# T002 — Phase 0 Hardware Matrix

**Status:** Pending  
**Plan:** [Validation Protocol §1](../plans/full/Rendering-Validation-and-Benchmark.md#1-phase-0-validation-scope), [§3](../plans/full/Rendering-Validation-and-Benchmark.md#3-performance-baseline)

## Goal

RTX 4070 SUPERと対象の4Kディスプレイ2台で、T01–T10、指定された通常Scene代表操作、VT / Session、30分以上のT10連続描画、および現在のDirect Display経路の性能Baselineを記録する。

## Acceptance criteria

- 対応する必須CaseすべてでF12静止/連続表示、GPU Readback、Validation、Synchronization Validationを確認。
- DSC状態をCaseごとにEnabled / Disabled / Unknownで記録する。
- 実画面の縞、複製、ちらつき、Rotation、Pixel欠落・反復、Frame混在、意図しないTearingを確認。
- Driver / Modeが原因という結論は独立した対照条件で裏付ける。
- 各RunのJSON Reportと、実画面・Kernel・Driver情報を関連づけて記録する。
- Rendering Validation and Benchmark Protocol §3のB01–B08をRelease Buildで計測する。Validation、GPU Readback、Forced GPU Synchronizationを無効にし、各Runを15秒Warm-up + 60秒計測、5回繰り返す。
- Outputごと・RunごとのRaw MeasurementをJSONまたはCSVで保存し、個別Runの統計と各Run p95の中央値をMarkdown要約へ記録する。
- 正確に取得できないMetricは推定値またはN/Aと取得方法を明記し、異なるRefresh RateのOutputを混ぜて集計しない。

## Execution dependency

T001のSelf-Testが実機で起動し、Readbackと終了処理を報告できるようになってから開始する。人の目での実画面確認が必要な項目は機械判定と区別する。

## Output selection and mode controls

- `AXIAL_OUTPUTS=DP-5`のように接続済みConnector名を指定すると、単独OutputのCaseを実行できる。未接続名や重複名は起動エラーになる。
- `AXIAL_TEST_CASE=T07`のようにCase IDを渡すと、TTYログとJSON Reportの環境情報に同じIDを記録する。
- `AXIAL_MAX_REFRESH_HZ=30`は全Output共通上限。`AXIAL_OUTPUT_REFRESH_HZ='DP-5=60;DP-6=30'`でOutput別上限を設定でき、個別値はglobal上限より優先する。
- 例: `AXIAL_OUTPUTS=DP-5 AXIAL_MAX_REFRESH_HZ=60 ./test.sh --self-test 10`、または`AXIAL_OUTPUT_REFRESH_HZ='DP-5=60;DP-6=30' ./test.sh --self-test 10`。
- 静止診断Readbackは`./test.sh --self-test 10 --static`、Frame IDを変化させる連続診断Readbackは`./test.sh --self-test 10`で取得する。
- 回転は`AXIAL_OUTPUT_LAYOUT='DP-5=0,0,0;DP-6=3840,0,90'`の形式で設定する。各Runのログに選択Output、上限、Layoutを残す。

## Progress log

- 2026-12-07: 実機試験は未実施。ユーザー提供の過去写真と`docs/workarounds.md`の記録は既知の観測として扱い、合格証拠にはしない。
- 2026-12-07: Phase 0 Gateに含まれる性能BaselineがTask条件から漏れていたため、B01–B08のRelease計測・反復・Raw Data保存条件を追加。性能計測は正確性検証とは別Runで行う。実機測定は未実施。
- 2026-12-07: T01–T10の単独Outputと混在Refresh Rateを再現できるようConnector選択とOutput別capを実装。`test.sh`は30Hzを既定値とし、選択条件を記録する。
- 2026-12-07: `cargo build`と`cargo build --features debug-test`、`cargo fmt --all -- --check`、`bash -n test.sh`、`git diff --check`が成功。実機Matrixと性能測定は未実施。
- 2026-12-07: 診断の静止ケースを実行できるようSelf-Testに`--static`を追加。省略時の連続描画と既定CLIは維持し、test.shログとJSONに実行Modeを記録する。
- 2026-12-07: `AXIAL_TEST_CASE`でPhase 0 Case IDをログとJSONに結びつける。
