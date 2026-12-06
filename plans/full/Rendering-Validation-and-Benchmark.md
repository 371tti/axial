# Rendering Validation and Benchmark Protocol

この文書は[Rendering Architecture](Rendering-Architecture.md)のPhase 0検証、Readback比較、性能Baselineの実施方法を定義する。
正確性の検証と性能計測は別に行う。

## 1. Phase 0 Validation Scope

### 1.1 Required Test Matrix

全条件の直積による総当たりは行わず、以下の必須Test Caseを実施する。

| ID | Output | Refresh Rate | Rotation |
|---|---|---|---|
| T01 | A | 30Hz | 0° |
| T02 | A | 60Hz | 0° |
| T03 | B | 30Hz | 0° |
| T04 | B | 60Hz | 0° |
| T05 | B | 30Hz | 90° |
| T06 | B | 60Hz | 90° |
| T07 | A + B | 30Hz / 30Hz | 0° / 90° |
| T08 | A + B | 60Hz / 30Hz | 0° / 90° |
| T09 | A + B | 30Hz / 60Hz | 0° / 90° |
| T10 | A + B | 60Hz / 60Hz | 0° / 90° |

Rotationは論理Output Transformを示す。実際の設置方向に合わせて90°または270°を使用する。
各Test Caseで次を確認する。

- F12静止診断パターン
- F12連続描画
- GPU Readback
- 実ディスプレイへの表示
- Vulkan Validation
- Synchronization Validation

通常SceneのViewport Movement / Scaling、Window Movement / Resize、F12の切り替え、Output間の独立更新は、T02、T06、T08、T09、T10を代表ケースとして検証する。
VT Switching、Session Pause / Resumeおよび長時間安定性はT10を主要構成とする。

### 1.2 DSC Recording

DSCを独立した総当たり軸にはしない。各Test Caseで実際の状態を`Enabled`、`Disabled`、`Unknown`のいずれかで記録する。

明示的に制御できる場合は、T10と異常が発生する構成についてEnabled / Disabledを比較する。制御できない場合は検証不能として記録する。Refresh Rateだけの変更をDSC無効化の根拠にしない。

### 1.3 Additional Isolation Runs

異常が発生した場合は関連する条件を個別に変え、一度に変更する変数を原則1つにする。

- Refresh Rate
- Rendering FPS
- Output Count
- Output Transform
- DSC
- Pixel Format
- Image Extent
- Memory Layout
- GPU Synchronization
- Presentation Backend

再現可能な描画異常を、検証範囲を縮小したことだけを理由に無視しない。

### 1.4 Phase 0 Completion Gate

対応している必須Test Caseがすべて正常であることを要求する。未対応Modeおよび制御不能なDSC状態は、未対応または未検証と明示する。

- Vulkan ValidationおよびSynchronization Validationで実装起因のエラーがない。
- F12診断パターンのGPU Readbackが参照画像と完全一致する。
- Final Presentation ImageのReadbackが取得可能な場合は正常である。
- 実ディスプレイに描画破損、縞、ちらつき、回転異常、意図しないTearingがない。
- 2台の4K Outputが正常に動作する。
- VT SwitchingおよびSession Pause / Resumeが正常に動作する。
- CPU、GPU、Presentationの性能Baselineが記録されている。
- T10で30分以上連続描画試験を行う。

DriverまたはDisplay Modeに起因する問題であることを独立検証できた場合に限り、既知の外部問題として記録し、正常な代替構成でPhase 1へ進むことを許容する。未解決の異常を根拠なくDriver Bugとして扱わない。

### 1.5 Feature-Gated CLI Self-Test

反復する診断と修正確認には、Cargo Feature `debug-test`で有効になるCLI自己診断を使用する。このFeatureはデフォルト無効とし、Featureを無効にしたBuildには診断専用CLIおよび診断専用コードを含めない。

```bash
cargo run --features debug-test -- --self-test --duration 10 --pattern diagnostic --readback --report result.json
```

`debug-test`付きでBuildしたBinaryはTTYから直接起動できる。自己診断はIPCや専用テスト基盤を使わず、通常のOutput初期化、描画、GPU同期、Presentation経路を通す。診断パターンは通常のScene描画経路に投入し、`--readback`指定時は独立CPU Referenceとの比較を行う。既存のCompletion / Presentation通知を監視し、実装が観測できる同期、Commit、Page Flipなどの異常も記録する。

`--duration`は秒単位の正数とし、単調時計で経過時間を測る。指定時間後に描画を止め、リソースを通常手順で終了してProcessを終了する。失敗時も取得済みの診断結果をReportへ出力して終了する。

JSON Reportには最低限、以下を含める。

- Schema Version、開始・終了時刻、実際の実行時間、診断Pattern / Version
- Output ID、Image Extent、Format、Transform、生成Frame数
- GPU Readbackの有無、Reference / Readback Hash、不一致数、最大Channel Error、最初の不一致座標
- Vulkan Validation / Synchronization ValidationのMessages
- GPU Completion / Presentationの失敗、欠落、Timeoutなどの観測結果
- 全体およびOutput別の`passed` / `failed` / `unsupported`状態

終了コードは以下に固定する。

| Exit Code | 意味 |
|---:|---|
| 0 | 診断を完了し、要求された検証項目をすべて通過 |
| 1 | 診断を実行したが、Pixel不一致または同期・Presentation異常を検出 |
| 2 | 引数不正、Feature無効、Output初期化失敗、必須検証の実行不能、Report書込み失敗 |

要求されたReadbackやValidationが実行できない場合は成功として扱わず、`unsupported`をReportに記録して終了コード2とする。終了コード0は、ソフトウェアから観測できる描画・同期・Presentationの検査が成功したことを示す。物理パネル上の縞やちらつきなどは機械的に完全確認できないため、実ディスプレイの目視確認、必須Test Matrix、T10の長時間試験を置き換えない。

## 2. Readback Comparison

### 2.1 Reference Image

F12診断パターンの仕様から、独立したCPU実装でReference Imageを決定的に生成する。GPU Shaderと同じ座標変換関数や描画アルゴリズムを共有しない。

生成入力:

- Physical Image Extent
- Logical Output Extent
- Output Transform
- Diagnostic Pattern Version

同一入力には常に同じ画像を生成する。GPU Readback側をRotation補正して、誤った描画方向を隠さない。期待するRotationはReference Image側に反映する。

### 2.2 Canonical Pixel Format

| Parameter | Value |
|---|---|
| Channel Order | RGBA |
| Channel Type | Unsigned 8-bit Integer |
| Bits per Pixel | 32 |
| Alpha | 255 |
| Row Order | Top to Bottom |
| Pixel Order | Left to Right |
| Row Stride | Width × 4 |
| Coordinate Origin | Top Left |

Canonical表現は`VK_FORMAT_R8G8B8A8_UNORM`相当とする。実際のGPU Image FormatをこのFormatに固定する必要はない。`R8G8B8A8` / `B8G8R8A8`のUNORM / SRGB形式をReadbackする場合はChannel OrderとRow Pitchを考慮して正規化する。Paddingは比較対象から除く。

UNORMとSRGBのFormat差を無条件に同一視しない。各描画経路が期待する符号化を明確にし、意図しないGamma変換やColor Space変換をReadback時に適用しない。

### 2.3 Color Space

基本F12診断はSDR、sRGB Primaries、sRGB Transfer Function、HDR Disabledとする。Vulkan Image FormatとPresentation Color Spaceは別に記録する。

基本パターンでは以下を無効にする。

- HDR
- Tone Mapping
- Color Correction
- ICC Profile Transformation
- Dithering
- Texture Filtering
- その他のVisual Effect

ReadbackではRaw Pixel Valueを比較する。各描画経路におけるCPU ReferenceとGPU出力の色符号化を明示する。

### 2.4 Diagnostic Pattern Requirements

パターンには以下を含める。

- 明確な水平・垂直境界
- RGB Color BarsとGrayscale
- Checkerboard
- 四隅の識別パターン
- 非対称な方向識別パターン
- 1 Pixel幅の境界線
- 行・列を識別できるパターン

基本パターンは浮動小数点演算や補間を避け、整数ベースで定義する。連続描画時はFrame IDなどで一部を変化させ、古いFrame、Buffer混在、部分更新漏れを検出する。

### 2.5 Comparison Tolerance

基本診断パターンは完全一致とする。

| Metric | Allowed Value |
|---|---:|
| Mismatched Pixels | 0 |
| Maximum Channel Error | 0 |
| Mean Absolute Error | 0 |

1 Pixelでも不一致ならFailedとし、平均誤差で破損を隠さない。浮動小数点、補間、Alpha Blending、Color Conversionを含む別診断にのみ、演算誤差を説明できる場合、初期値として最大1 LSBを許容する。この許容値は基本F12診断には適用しない。

### 2.6 Comparison Report

比較結果には以下を記録する。

- Output ID、Frame ID
- Image Extent、Image Format、Color Space、Output Transform
- Reference Hash、Readback Hash
- Mismatched Pixel Count、Mismatch Ratio
- Maximum Channel Error、Mean Absolute Error
- Mismatch Bounding Box、First Mismatched Coordinate

不一致時はReference Image、Readback Image、Difference Imageを保存する。正常時は原則として比較結果とHashのみを保存する。

### 2.7 Physical Display Check

GPU Readbackと実ディスプレイの確認を分離する。ReadbackにはPixel単位の完全一致を要求する。実表示では破損、縞、ちらつき、回転異常、Pixelの欠落や反復、Frame混在、意図しないTearingを確認する。

カメラ撮影画像のPixel単位比較は要求しない。カメラ、Display Controller、色変換、物理パネルによる差があるためである。

## 3. Performance Baseline

### 3.1 Measurement Environment

同一条件を保ち、以下を記録する。

- GPU、GPU Driver Version、Kernel Version、Vulkan API Version
- Axial Commit ID、Build Configuration、Presentation Backend
- Output Configuration、Refresh Rate、Output Transform、DSC State
- Pixel Format、DRM Format Modifier
- GPU Frames in Flight、Scanout Buffer Count、GPU Power Configuration

性能計測にはRelease Buildを使用する。Validation Layers、Synchronization Validation、GPU-Assisted Validation、GPU Readback、Forced GPU Synchronization、Verbose Loggingを無効にする。軽量TracingとGPU Timestamp Queryは有効にしてよい。正確性検証とは別に計測する。

### 3.2 Benchmark Scenarios

| ID | Scenario |
|---|---|
| B01 | Static Scene / Idle |
| B02 | Single Output Continuous Rendering |
| B03 | Dual Output Continuous Rendering |
| B04 | Continuous Viewport Movement |
| B05 | Continuous Viewport Scaling |
| B06 | Continuous Window Movement |
| B07 | Continuous Window Resize |
| B08 | Independent Multi-Output Updates |

同じScene、Window配置、操作経路、操作速度を使い、可能な限り固定Input Sequenceを使用する。乱数を使う場合はSeedを固定する。B01では不要な描画が発生しないことも評価する。

### 3.3 Measurement Duration

| Parameter | Value |
|---|---:|
| Warm-up Duration | 15秒 |
| Measurement Duration | 60秒 |
| Repetitions | 5回 |
| Minimum Samples for Frame Percentiles | 100 |
| Background Load | 最小限 |

Warm-upは集計対象に含めない。Frame Percentileに必要なSample数が不足する場合は計測時間を延長する。正常なIdle状態などFrameが生成されないScenarioのFrame TimingはN/Aとし、不足Sampleを人工的に補わない。

### 3.4 Metrics

最低限、以下を記録する。

**CPU:** CPU Time per Frame、Scene Preparation Time、Command Recording Time、Submission Time、Event Loop Latency、Process CPU Usage。

**GPU:** GPU Rendering Time、GPU Queue Waiting Time（取得可能な場合）、GPU Memory Usage、GPU Busy Ratio。

**Presentation:** Presentation Latency、Presentation Interval、Input-to-Presentation Latency、Deadline Miss Rate、Dropped Frame Count、Frames in Flight、Buffer Pool Pressure。

正確に取得できない指標は推定値またはN/Aと区別する。Input-to-Presentation LatencyをInput-to-Photon Latencyとして扱わない。OutputごとのFrame Timingを分け、異なるRefresh RateのOutputを無条件に集計しない。

### 3.5 Percentile Calculation

p95にはNearest Rank Methodを使用する。昇順Sampleを`x_1 ≤ … ≤ x_n`とすると、`P_q = x_ceil(qn)`であり、`P_95 = x_ceil(0.95n)`とする。

概念的なRust実装:

```rust
fn percentile_95(samples: &mut [u64]) -> Option<u64> {
    if samples.is_empty() {
        return None;
    }

    samples.sort_unstable();
    let rank = (samples.len() * 95).div_ceil(100);
    Some(samples[rank - 1])
}
```

時間値は原則Nanosecondの整数で保持する。浮動小数点への変換は表示・集計時に行う。

### 3.6 Aggregation Across Runs

各RunでSample Count、Mean、p50、p95、p99、Maximum、Deadline Miss Rateを計算し、5 Runを独立に保持する。正式比較用の代表p95は各Runのp95の中央値とする。

```text
representative_p95 = median(p95_run_1, ..., p95_run_5)
```

Minimum Run p95、Maximum Run p95、各Runの個別結果も記録する。全Sampleを結合したPooled p95は補助指標として記録してよい。遅いRunを理由なく除外しない。

### 3.7 Deadline Miss Rate

```text
MissRate = MissedDeadlines / RequiredPresentationDeadlines × 100
```

分母には新規描画が必要なPresentation Deadlineだけを含める。静止画面に対する不要な描画の省略をDeadline Missに含めない。意図的なScene更新の統合と処理能力不足によるMissを区別する。

Backend間で比較可能なPresentation要求とDeadlineを定義する。表示完了情報を正確に取れない場合は推定値またはN/Aとする。

### 3.8 Performance Regression

同一ScenarioとOutput構成で変更前後の代表値を比較する。

```text
Regression = (T_new - T_baseline) / T_baseline × 100
```

| Metric | Maximum Allowed Regression |
|---|---:|
| CPU Time p95 | 10%未満 |
| GPU Rendering Time p95 | 10%未満 |
| Presentation Latency p95 | 1 Refresh Interval未満 |
| Deadline Miss Rate | 1 Percentage Point未満 |

Baselineが0または測定分解能に対して小さい場合は相対変化率でなく絶対値を使う。測定変動によって閾値判定が変わる場合は追加計測する。

### 3.9 Baseline Storage

BaselineをAxial Commit IDおよび環境情報とともにJSONまたはCSVで保存する。人間向け要約はMarkdownにする。可能な限りFrame単位のRaw Measurementも保持し、後から別のPercentileや集計方法で再評価できるようにする。

## 4. Final Decisions

| 項目 | 決定 |
|---|---|
| Phase 0 | 必須Test Matrix + 代表操作ケース |
| 全組み合わせの総当たり | 行わない |
| DSC | 状態記録 + 必要な構成で比較 |
| Reference Image | 独立したCPU実装 |
| Canonical Pixel Format | RGBA8 |
| Reference Color Space | SDR / sRGB |
| 基本Readback許容差 | 0 |
| 浮動小数点診断の初期許容差 | 最大1 LSB |
| Warm-up | 15秒 |
| Measurement | 60秒 |
| Repetitions | 5回 |
| Percentile Method | Nearest Rank |
| Representative p95 | 各Runのp95の中央値 |
| Raw Measurement Storage | JSON / CSV |
| Benchmark Build | Release |
| Validation during Benchmark | Disabled |
| Self-Test Cargo Feature | `debug-test`、デフォルト無効 |
| Self-Test Result | JSON Report + Exit Code |

検証網羅性自体を目的とせず、少ない検証で原因を特定する力を高める。正確性条件は厳格に維持する。計測時間、反復回数、Regression Budgetなどは実測結果と測定変動に基づいて調整できる。
