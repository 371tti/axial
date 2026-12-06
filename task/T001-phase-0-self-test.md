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

- `src/main.rs`にはCLI引数処理がなく、通常起動で`backend::run()`を呼ぶ。
- `src/wm.rs`のF12は`debug_output`を切り替え、`shaders/composite.slang`が診断パターンを出す。
- `src/vulkan.rs`のRender TargetはDevice Localで、GPU ReadbackとCPU Reference比較はない。
- `src/vulkan.rs`はPresent完了を`wait_for_present(..., u64::MAX)`で待つ。完了通知の欠落時に終了しない懸念があり、診断で観測可能にする必要がある。

## Implementation notes

- 診断引数と専用レポート型は`#[cfg(feature = "debug-test")]`で囲う。
- CLI構文だけを扱う小さな手動Parserで十分なら、新しいCLI依存を追加しない。
- JSONの安全な生成には既存依存を再利用できるか確認し、不要な依存を増やさない。
- GPU処理中のBufferをReadback目的で再利用しない。GPU完了とPresentation完了を混同しない。
- 描画ShaderとCPU Referenceで座標変換実装を共有しない。

## Progress log

- 2026-12-07: 現行コードを確認。CLI、Readback比較なし。Present完了は無期限wait。実装着手前。
