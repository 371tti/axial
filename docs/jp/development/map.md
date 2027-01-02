# コードマップ

[目次](../index.md)

[Cargo.toml](../../../Cargo.toml) の `[workspace]` でクレート構成を確認できます。既定のビルド対象はルートの `axial` と `axial-ui` です。設計の背景は[設計思想](principles.md)、依存方向と状態の所有者は[アーキテクチャ](architecture.md)を参照してください。

## セッションとウィンドウ操作

| 変更したい箇所 | 実装の入口 |
|---|---|
| 起動とログイン | `axial` の [CLI](../../../src/main.rs)・[イベントループ](../../../src/runtime.rs)・[greetd 連携](../../../src/greeter.rs)。ログイン画面への登録やポータル設定は [session/](../../../session/) |
| 設定項目 | [config.yaml](../../../config.yaml) の既定値、[axial-config](../../../crates/axial-config/src/lib.rs) の型と検証、[axial-ui](../../../crates/axial-ui/src/pages.rs) の設定画面、[再読み込み](../../../src/runtime/live.rs) |
| キーやマウスの操作 | [デバイス入力](../../../src/input.rs)、[キーの割り当て](../../../crates/axial-config/src/bindings.rs)、`axial-wm` の[押下状態](../../../crates/axial-wm/src/bindings.rs)と[操作処理](../../../crates/axial-wm/src/lib.rs) |
| ウィンドウの位置と移動 | [配置と重なり順](../../../crates/axial-wm/src/placement.rs)・[移動先の選択](../../../crates/axial-wm/src/navigation.rs)・[アニメーション](../../../crates/axial-wm/src/animation.rs) |
| WMC コマンド | [wmc.yaml](../../../wmc.yaml) の設定、`axial-management` の[構文と候補](../../../crates/axial-management/src/command/)、[パネル](../../../crates/axial-ui/src/panel.rs)、[コマンド実行](../../../src/runtime/management.rs) |

## Wayland と描画

| 変更したい箇所 | 実装の入口 |
|---|---|
| クライアントの要求 | `axial-wl` の[プロトコル別処理](../../../crates/axial-wl/src/wayland/)、[Xwayland](../../../crates/axial-wl/src/wayland/xwm.rs)、[設定用 XML](../../../crates/axial-wl/axial-settings-v1.xml) |
| 描画範囲 | [Surface とウィンドウの対応](../../../src/desktop.rs)、`axial-core` の[描画要素と切り抜き](../../../crates/axial-core/src/scene.rs)・[可視領域と差分計算](../../../crates/axial-core/src/damage.rs) |
| 描画内容 | [描画リスト](../../../src/draw.rs)、`axial-renderer` の[GPU コマンド](../../../crates/axial-renderer/src/commands.rs)・[シェーダー](../../../crates/axial-renderer/src/shader.slang)、[カスタムシェーダーの例](../../../examples/shaders/) |
| フレームのタイミング | [描画予約](../../../src/runtime/schedule.rs)・[Frame Callback](../../../src/runtime/callbacks.rs)・[提出](../../../src/runtime/submit.rs)・[表示通知](../../../src/runtime/presentation.rs) |
| モニター構成 | [GPU と出力の検出](../../../src/output.rs)、[接続変更](../../../src/runtime/outputs.rs)、[DRM/KMS](../../../crates/axial-wl/src/kms.rs) |

## 外部操作とリモートデスクトップ

| 変更したい箇所 | 実装の入口 |
|---|---|
| Control ソケット | [要求と応答の型](../../../crates/axial-management/src/control.rs)・[受信処理](../../../src/runtime/control/socket.rs)・[権限確認と実行](../../../src/runtime/control.rs) |
| MCP と RD に共通の操作 | [axial-desktop](../../../crates/axial-desktop/src/lib.rs) の制御接続と[画面取得](../../../crates/axial-desktop/src/capture.rs) |
| MCP ツール | [axial-mcp](../../../crates/axial-mcp/src/main.rs) のツール定義、[観測](../../../crates/axial-mcp/src/desktop.rs)、[操作列の実行](../../../crates/axial-mcp/src/actions.rs) |
| RD の通信と映像 | `axial-rd` の[メッセージ定義](../../../crates/axial-rd/src/protocol.rs)・[エンコード](../../../crates/axial-rd/src/encode.rs)・[デコード](../../../crates/axial-rd/src/decode.rs) |
| RD の接続と操作 | [rd.yaml](../../../rd.yaml)、[axial-rd-server](../../../crates/axial-rd-server/src/main.rs) の接続受付、[axial-rd-client](../../../crates/axial-rd-client/src/main.rs) の接続開始と[ビューアー](../../../crates/axial-rd-client/src/viewer.rs) |
| Android 版 RD | [Kotlin の画面と入力](../../../android/app/src/main/java/dev/axial/rd/)、[axial-rd-android](../../../android/native/src/lib.rs) の JNI、[MediaCodec 向けの映像変換](../../../crates/axial-rd/src/android.rs)、[Gradle 設定](../../../android/app/build.gradle.kts) |

## ビルド・テスト・配布

- [ソースビルド](contributing.md)と起動は [run.sh](../../../run.sh) から追えます。[cargo.py](../../../packaging/cargo.py) が Smithay に[パッチ](../../../packaging/patches/)を適用します。
- [テスト](testing.md)は [test.sh](../../../test.sh) から実行します。検証項目の選択は[検証スイート](../../../tests/verify.py)、操作の追加は[操作シナリオ](../../../tests/cases/)、起動条件の変更は[一時セッション](../../../tools/headless.py)を確認します。[GTK プレビュー](../../../tools/viewport.py)とテストは[通信形式](../../../tools/axial_socket.py)を共有します。
- [性能測定](performance.md)では[本体の統計](../../../src/stats.rs)、[ベンチマーク](../../../tests/benchmarks/)、[CPU 時間と電力量の測定](../../../tools/measurement.py)、[GPU API の比較](../../../tools/gpu-api/)を使います。
- 配布物の作成は [release.py](../../../packaging/release.py)、ローカル導入は [install.sh](../../../install.sh)、AUR 版は [PKGBUILD](../../../packaging/aur/axial-git/PKGBUILD) を確認します。自動化は [dev の検証](../../../.github/workflows/dev.yml)・[リリース](../../../.github/workflows/release.yml)・[文書の公開](../../../.github/workflows/docs.yml)に分かれます。
- 同梱のフォントやカーソルは [third_party/](../../../third_party/)、ライセンスは [THIRD_PARTY.md](../../../THIRD_PARTY.md) にあります。
- 文書を変更するときは[更新手順](../../README.md)と[公開前の確認項目](../../../plans/documentation.md)を参照してください。
