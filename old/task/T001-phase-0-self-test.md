# T001 — Phase 0 CLI Self-Test

**Status:** In progress  
**Plan:** [Architecture §18.5 / Phase 0](../plans/full/Rendering-Architecture.md#185-feature-gated-self-test), [Validation Protocol §1.5](../plans/full/Rendering-Validation-and-Benchmark.md#15-feature-gated-cli-self-test)

## Goal

TTYから実行できる自己診断CLIを実装し、現行の通常描画・GPU同期・Presentation経路を使って、診断パターンのGPU出力と自動検査結果をJSONおよび終了コードで返す。

## Acceptance criteria

- Cargo Feature `debug-test`はデフォルト無効。
- Feature無効のBuildに診断CLIと診断専用実装がコンパイルされない。
- Feature有効Buildで以下を受け付ける。

  ```bash
  axial --self-test --duration 10 --pattern diagnostic --readback --report result.json
  ```

- TTYから起動し、通常のOutput初期化、診断Scene、Renderer、同期、Presentation経路を通る。IPCや専用テスト基盤は追加しない。
- `--duration`経過後に正常なリソース終了を行い自動終了する。
- GPU Readbackを独立CPU Referenceと比較し、行/列stride、Format、Channel Order、Transformを考慮して不一致を検出する。
- Validation、GPU completion、Present/flipに関するソフトウェア可観測の異常をReportへ記録する。
- JSON ReportにTest環境、Output/Frame情報、Readback比較結果、異常、Output別と全体の状態を含める。
- Exit codeはProtocol §1.5に従う。必須検査が実施不能な場合にPassを返さない。
- Self-TestのPassを物理ディスプレイの正常性や必須Test Matrixの代替として扱わない。

## Current evidence

- `src/main.rs`のCLIと`debug-test`専用モジュールを実装済み。Featureはデフォルト無効で、`serde_json`もFeature有効時だけ依存する。
- 診断パターンにRGB Bars、Grayscale、Checkerboard、色分けした境界、四隅、上向き矢印、Frame ID表示を実装した。CPU Referenceは別のRust実装で論理Output座標に生成し、Output Transformの逆写像でphysical Readback画像へ配置する。Shader側は通常描画と同じ整数論理座標変換を使う。Logical / Physical Extentの組み合わせがtransformと整合しない場合は失敗として記録する。
- Compute Target Bufferを毎Frame ReadbackしてRGBA8に正規化し、完全一致で比較する。Surfaceが`TRANSFER_SRC`を許す場合はPresentation Imageも別StageとしてReadbackする。未対応ならそのStageを`unsupported`と記録する。
- JSONに環境、物理/論理Extent、Output Transform、Surface Current Transform、Swapchain Pre-transform、Swapchain Image Count / 比較Sampleごとの取得Index、Refresh Rate、GPU/Driver/Vulkan情報、Format、Color Space、Readback Stage別のFrame数・Hash・比較結果・Validation Messageを記録する。不一致時はStageごとに最初のReference / Readback / Difference画像をRaw RGBAで保存する。
- 自己診断時のGPU Fence / Present Waitは500ms Timeoutを使い、完了しない場合はPassにしない。通常起動の無期限Waitは未変更で、原因調査Task T003に残す。
- Readback CPUアクセスの前に、各OutputのSubmission Fenceを明示的に待つ。Present Waitは表示完了の通知なので、Host Readback前のRender Fence待ちとして代用しない。
- Validation callbackのMessage BufferはSessionと共有し、Vulkan Output / Instance破棄時のMessageもself-test Reportへ取り込む。Callback userdataはInstance破棄完了まで保持する。
- 起動失敗、または既知のruntime異常なしに必須Frame / Output別Compute Readbackが得られない場合は`unsupported` / exit code `2`とし、描画・同期・Presentation異常の`failed` / exit code `1`と区別する。
- 起動後の同期・Presentation・描画エラーは、最初のReadback前に発生しても`failed` / exit code `1`とする。Output初期化失敗や検証機能・必須Readbackの実行不能は`unsupported` / exit code `2`とする。
- `cargo fmt --all -- --check`、`cargo build --features debug-test`、`cargo build`、`bash -n test.sh`、`git diff --check`が成功。警告なし。
- Feature有効時にVT1から起動を試す安全なCLI smokeで、TTY制限により終了コード2と`unsupported` JSON Reportが生成された。これは引数・初期化失敗Report経路の確認であり、GPUや描画経路の検証ではない。
- `--static`を指定した場合は最初の診断FrameをReadbackした後に再描画を強制せず、指定Durationまで待機する。省略時はFrame IDを更新する連続描画となり、Reportに`render_mode`を記録する。
- TTY3実機で2回起動を確認。両Runとも2 OutputのCompute Target / Presentation Image Readbackは完全一致したが、各Run 1 Frameで停止し、両OutputのAcquire後Image Layout TransitionにSynchronization Validationの`WRITE_AFTER_READ`が出た。Self-Testは`failed`。詳細はT003の実機記録を参照。

## Implementation notes

- 診断引数と専用レポート型は`#[cfg(feature = "debug-test")]`で囲う。
- CLI構文だけを扱う小さな手動Parserで十分なら、新しいCLI依存を追加しない。
- JSONの安全な生成には既存依存を再利用できるか確認し、不要な依存を増やさない。
- GPU処理中のBufferをReadback目的で再利用しない。GPU完了とPresentation完了を混同しない。
- 描画ShaderとCPU Referenceで座標変換実装を共有しない。

## 実機での起動方法

TTY3から次を実行する。30Hz上限はDSC切り分け用で、DSC無効化の証明ではない。

```bash
./test.sh --self-test 10
```

静止パターンは`./test.sh --self-test 10 --static`で実行する。直接起動ではCLIに`--static`を追加する。

このスクリプトは通常の`test.sh`と同じ30Hz上限・Kernel Log収集を適用し、JSONを`test-logs/`に保存する。直接起動する場合:

```bash
AXIAL_MAX_REFRESH_HZ=30 cargo run --features debug-test -- \
  --self-test --duration 10 --pattern diagnostic --readback \
  --report test-logs/self-test.json
```

Exit code `0`はCPU Reference一致、Synchronization Validation有効、観測されたValidation Errorなしを示す。Presentation Image ReadbackがDriver/Surfaceにより非対応でも、そのStageは`unsupported`として明示し、Compute出力の比較結果とは分けて読む。物理Displayの目視とTest Matrixは引き続き必要。

## Progress log

- 2026-12-07: 現行コードを確認。CLI、Readback比較なし。Present完了は無期限wait。実装着手前。
- 2026-12-07: Feature-gated CLI、CPU Reference、Compute Target Readback、任意のPresentation Image Readback、Synchronization Validation記録を実装。Feature有効/無効の`cargo check`が成功。TTY3実機起動と正常終了の確認待ち。
- 2026-12-07: Feature有効/無効Build、format、Shell構文、差分検査が成功。VT1からの安全なsetup-failure smokeでJSONと終了コード2を確認。実機描画の検査は未実施。
- 2026-12-07: 静的ReviewでValidation callback userdataのInstance teardown中の寿命不足を修正。Validation Message sinkをSessionと共有し、終了処理で追加されたMessageを最終Reportへ反映するようにした。Feature有効/無効の`cargo build`が成功。実機検証は未実施。
- 2026-12-07: 必須FrameまたはCompute Readbackが欠ける状態を`unsupported` / exit code `2`に分類するよう修正。Presentation Image Readbackの任意非対応は引き続き個別Stageで表示する。
- 2026-12-07: 上記終了状態の修正後に`cargo fmt --all`、Feature有効/無効の`cargo build`、`git diff --check`が成功。実機検証はTTY3での起動が必要。
- 2026-12-07: Static ReviewでF12 / CLI診断がOutput Transformを無視していたため修正。Shaderは通常描画と同じ論理pixel mappingを整数座標で利用し、CPU Referenceは独立した逆変換で論理Patternを物理Readbackへ配置する。Feature有効BuildでSlang Shaderを含むコンパイルが成功。全8 Transformの実機Readbackは未確認。
- 2026-12-07: Host Readback前にPresent WaitだけではRender Fenceの代わりにならないため、Self-Test内で各OutputのSubmission Fenceを500ms以内で明示待機するよう修正。runtime errorのexit code分類も、Frame未取得だけで`unsupported`に覆われないよう調整。Feature有効/無効のBuild、format、shell構文、差分検査が成功。実機検証は未実施。
- 2026-12-07: Readback長がReferenceと異なる場合に一致扱いになり得たCPU比較を修正し、末尾の欠落・余剰バイトもPixel不一致として記録、Difference画像へ反映するようにした。Feature有効/無効Build、format、shell構文、差分検査が成功。実機検証は未実施。
- 2026-12-07: Readback長異常のMismatch座標がReference画像の外へ出ないよう補正。画像外の余剰データは末尾Pixelに紐づけ、既存の不一致数とLength差で異常を判定する。実機検証は未実施。
- 2026-12-07: Output TransformとVulkan SurfaceのCurrent Transform / Swapchain Pre-transform設定値をJSONへ分けて記録するよう追加。回転の設定値とWSIへ指定する変換を実機Report上で照合できる。`cargo fmt --all -- --check`、Feature有効/無効の`cargo build`が成功。実機Reportは未取得。
- 2026-12-07: Self-Testの各比較Sampleに取得したSwapchain Image Indexを、Output情報にSwapchain Image Countを追加。Output単位のPresent IDとともに先頭の比較Sampleと不一致Sampleの画像Indexを追える。`cargo fmt --all`およびFeature有効/無効の`cargo build`が成功。実機Reportは未取得。
- 2026-12-07: TTY3実機でSelf-Testを2回実施。各RunはValidation Errorを検出して`failed`となり、修正前の現行経路では2 Output各1 FrameのみReadback。実機検証は継続。
- 2026-12-07: Acquire後のImage Layout TransitionのStage修正後、TTY3でSelf-Testを再実行。JSONは`passed`、Synchronization Validationは有効でerror/warningなし、DP-5/DP-6双方のCompute TargetとPresentation Image Readbackは完全一致した。一方で各Outputは1 Frameのみ、要求10秒に対し経過24.8秒。ユーザー撮影の画面では以前と同じ下側ノイズが残り、Kernel Logにも両headのFlip Timeoutが記録された。内部画像一致は物理Scanout正常の証明にならない。JSON: [self-test-20261207-114744-89065.json](../test-logs/self-test-20261207-114744-89065.json)、Log: [axial-diagnostic-20261207-114744-89065.log](../test-logs/axial-diagnostic-20261207-114744-89065.log)。
- 2026-12-07: 次回のOutput単独比較でAcquire / Queue Submit / Queue Present / Present Wait / Fence Waitの所要時間を比較できるよう、`debug-test`時だけ各StageのNanosecond計測をJSONの比較Sampleへ追加。通常Buildには計測コードを含めない。TTY3での再確認待ち。

## 下側ノイズのOutput単独比較

一度に変更する条件をOutput数だけにするため、DP-5とDP-6を個別に同じ30Hz・連続診断で実行する。写真、JSONの`duration_ms` / `presented_frame_count` / `timings_ns`、Kernel Logを比較する。

```bash
AXIAL_TEST_CASE=DP-5-single AXIAL_OUTPUTS=DP-5 ./test.sh --self-test 10
AXIAL_TEST_CASE=DP-6-single AXIAL_OUTPUTS=DP-6 ./test.sh --self-test 10
```
