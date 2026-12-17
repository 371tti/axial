# Axial 利用ガイド

[English](../en/guide.md) · [概要](../../README.md) · [設定例](../../config.yaml) · [設計仕様](architecture.md) · [Wayland API](wayland-api.md)

コマンドはリポジトリのルートで実行します。すでに別のデスクトップを使っている場合は、[ヘッドレス起動](#画面を切り替えずに試す)で試せます。

| 目的 | ガイド |
|---|---|
| キーやマウスで操作する | [基本操作](guide/controls.md) · [ウィンドウの検索と配置](guide/controls.md#wmc) |
| 環境を整える | [設定とショートカット](guide/settings.md) · [日本語入力](guide/settings.md#キーボードと日本語入力) · [Dux Modular Shell](guide/settings.md#シェルとアプリの起動) |
| 画面を管理する | [複数モニターと回転](guide/settings.md#複数の物理出力) · [画面ロック](guide/sharing.md#画面ロック) |
| 共有する | [Discord とスクリーンショット](guide/sharing.md) · [リモートデスクトップ](guide/remote-desktop.md) |
| AI から画面を操作する | [axial-mcp の登録](guide/viewport.md#axial-mcp) · [ツール仕様](axial-mcp.md) |
| Viewport を操作する | [Viewport と Seat](guide/viewport.md) · [操作 GUI](guide/viewport.md#viewport-操作-gui) · [ソケット仕様](guide/viewport.md#ソケット仕様) |
| 動作を確認する | [描画テスト](guide/testing.md) · [TTY での確認](guide/testing.md#tty-での表示確認) · [4K の表示崩れ](guide/testing.md#4k-で画面が帯状に崩れる場合) |
| 不具合を切り分ける | [既知の問題・回避策・環境固有の挙動](guide/workarounds.md) |

## ビルド

Rust、Slang の `slangc`、Vulkan 1.3 対応ドライバ、libgbm（`gbm_bo_create_with_modifiers2` 対応）、libseat、libinput、libevdev、libudev、libdbus-1、xkbcommon、Cairo、pkg-config が必要です。

```bash
cargo build --locked -p axial -p axial-rd-server -p axial-mcp
target/debug/axial --check-config --config ./config.yaml
```

## 画面を切り替えずに試す

次の例はリポジトリの設定で 30 秒間起動します。モニターには表示されません。[操作用ソケット](guide/viewport.md#ソケット仕様)から画面取得と入力を試せます。

```bash
target/debug/axial --config ./config.yaml --headless 1280x720 --duration 30 --agent seat0
```

## TTY から起動

別の TTY に一般ユーザーでログインして `./run.sh` を実行します。Alacritty が必要です。**Super** を押しながらマウスを動かすと表示範囲が移動します。

`./run.sh` はビルド後、利用可能な最初の DRM カード上の接続画面を自動選択して Alacritty を開きます。画面ごとに画素数が最大のモードの中から最高 Hz を選び、検出順に左から右に並べます。端末を閉じるか **Ctrl + Alt + Esc** で終了します。出力名、Hz、実行秒数の順に指定できます。秒数を省くと時間制限はありません。

```bash
./run.sh DP-5 60 30
./run.sh DP-5 60 120 --agent alice
./run.sh --headless 1280x720 --duration 30 --agent seat0 -- alacritty
```

先頭がオプションなら引数をそのまま Axial に渡します。たとえば `./run.sh --output DP-5 --hz 60` なら、設定したシェルを自動起動し、端末は必要なときだけ **Home + Enter** で開けます。`AXIAL_VALIDATION=1` で Vulkan と同期の検証を有効にできます。起動先のアプリにもこの環境変数の設定が継承されます。

## ログイン画面から起動

ログイン画面のセッション一覧に Axial を追加するには、リポジトリから次を実行します。

```bash
./install.sh
```

リリース版をビルドし、`/usr/share/wayland-sessions/axial.desktop` と `/usr/local/bin/axial-session` を登録します。起動時に画面とモードを自動選択します。出力名やリフレッシュレートを変える場合は `/usr/local/bin/axial-session` の `args` を編集してください。[MCP サーバー](guide/viewport.md#axial-mcp) も `/usr/local/bin/axial-mcp` にインストールします。`./install.sh uninstall` でログイン項目、ランチャー、MCP サーバーを削除します。

ChatGPT Desktop または Codex を検出すると、未登録の場合に限り MCP の登録を確認します。画面の閲覧、共有ウィンドウの一覧取得・配置、カメラとキーボード・マウスの操作を許可する場合は `y` を入力します。Enter で見送れます。アンインストール時には、このスクリプトが登録し、その後変更されていない設定だけを解除します。

登録後はリポジトリ内の `target/session/` のコピーを使います。開発用にビルドし直しただけでは更新されません。更新時は `./install.sh` で再登録してからログインし直してください。ランチャーの編集内容は再登録時に上書きされます。
