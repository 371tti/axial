# Axial ドキュメント / Documentation

**[インストールと最初の操作](jp/guide.md)** · **[Install Axial and get started](en/guide.md)** · [操作動画 / Watch the controls (47 s)](assets/axial-controls.mp4)

## 利用ガイド / User guides

| 日本語 | English |
|---|---|
| [ウィンドウ操作](jp/guide/controls.md) · [矢印キー](jp/guide/controls.md#矢印キーの早見表) · [マウス](jp/guide/controls.md#マウス操作) · [Swap](jp/guide/controls.md#swap) | [Window controls](en/guide/controls.md) · [Arrow keys](en/guide/controls.md#arrow-key-reference) · [Mouse](en/guide/controls.md#mouse-controls) · [Swap](en/guide/controls.md#swap) |
| [コマンドパレットで探す・並べる](jp/guide/controls.md#wmc) · [ショートカット一覧](jp/guide/controls.md#よく使うキー) | [Find and arrange windows with WMC](en/guide/controls.md#wmc) · [Common shortcuts](en/guide/controls.md#common-shortcuts) |
| [設定画面](jp/guide/settings.md) · [キーの割り当て](jp/guide/settings.md#ショートカット) · [設定ファイル](jp/guide/settings.md#設定ファイルの選び方) | [Settings](en/guide/settings.md) · [Key bindings](en/guide/settings.md#shortcuts) · [Configuration files](en/guide/settings.md#choosing-a-configuration-file) |
| [DMS](jp/guide/settings.md#dux-modular-shelldmsの設定例) · [日本語入力](jp/guide/settings.md#キーボードと日本語入力) · [複数画面](jp/guide/settings.md#複数の物理出力) · [X11](jp/guide/settings.md#x11-アプリを使う) | [DMS](en/guide/settings.md#dux-modular-shell-dms-example) · [Keyboard and IME](en/guide/settings.md#keyboard-and-japanese-input) · [Displays](en/guide/settings.md#multiple-physical-outputs) · [X11](en/guide/settings.md#run-x11-applications) |
| [画面共有](jp/guide/sharing.md) · [スクリーンショット](jp/guide/sharing.md#スクリーンショット) · [画面ロック](jp/guide/sharing.md#画面ロック) | [Screen sharing](en/guide/sharing.md) · [Screenshots](en/guide/sharing.md#screenshots) · [Screen locking](en/guide/sharing.md#screen-locking) |
| [ログイン画面と認証前の RD](jp/guide/greeter.md) | [Login screen and pre-login RD](en/guide/greeter.md) |
| [リモートデスクトップ](jp/guide/remote-desktop.md) · [画質と帯域](jp/guide/remote-desktop.md#画質と帯域) | [Remote desktop](en/guide/remote-desktop.md) · [Quality and bandwidth](en/guide/remote-desktop.md#image-quality-and-bandwidth) |
| [Viewport と Seat](jp/guide/viewport.md) · [入力機器の割り当てと共有](jp/guide/settings.md#物理入力の-seat) · [AI から操作する](jp/guide/viewport.md#axial-mcp) | [Viewports and seats](en/guide/viewport.md) · [Assign and share devices](en/guide/settings.md#physical-input-seats) · [Control Axial with MCP](en/guide/viewport.md#axial-mcp) |
| [更新と削除](jp/guide.md#更新と削除) · [既知の問題と回避策](jp/guide/workarounds.md) | [Update or uninstall](en/guide.md#update-or-uninstall) · [Known issues and workarounds](en/guide/workarounds.md) |

<a id="開発者向け--development"></a>
## 設計と開発 / Design and development

| 日本語 | English |
|---|---|
| [設計仕様の目次](jp/architecture.md) · [対応範囲](jp/architecture.md#対象範囲) · [Wayland API 対応表](jp/wayland-api.md) | [Architecture and specifications](en/architecture.md) · [Scope](en/architecture.md#scope) · [Wayland protocols](en/wayland-api.md) |
| [ソースビルド](jp/guide.md#ソースからビルドする) · [自動検証](jp/guide/testing.md) · [実機確認](jp/guide/testing.md#tty-での表示確認) · [受け入れ条件](jp/validation.md) | [Build from source](en/guide.md#build-from-source) · [Automated tests](en/guide/testing.md) · [Display tests](en/guide/testing.md#display-verification-from-a-tty) · [Acceptance criteria](en/validation.md) |
| [テスト API](jp/guide/testing.md#ケースを追加する) | [Test API](en/guide/testing.md#adding-a-case) |

## API

| 日本語 | English |
|---|---|
| [API と安定性](jp/api.md) · [Control v1](jp/api/control.md) · [MCP 仕様](jp/axial-mcp.md) | [APIs and stability](en/api.md) · [Control v1](en/api/control.md) · [MCP specification](en/axial-mcp.md) |

## 性能と測定記録 / Performance and measurements

| 日本語 | English |
|---|---|
| [比較手順](jp/guide/testing.md#性能を比較する) · [最適化の判断基準](jp/rendering-optimization.md) | [Run benchmarks](en/guide/testing.md#comparing-performance) · [Optimization criteria](en/rendering-optimization.md) |
| [描画・画面取得](jp/damage-benchmarks.md) · [RD の通信と画質](jp/rd-performance.md) | [Rendering and capture](en/damage-benchmarks.md) · [RD throughput and quality](en/rd-performance.md) |
| [4K 合成の OpenGL・Vulkan・独自 API 比較](jp/gpu-api.md) | [4K composition with OpenGL, Vulkan and a custom API](en/gpu-api.md) |

## 更新手順

1. まず `docs/jp/` を更新します。公開範囲と安定性は `api.md`、制御ソケットの仕様は `api/control.md` に記載します。利用手順は `guide.md` と `guide/`、設計上の決定は `architecture.md` と分野別仕様に記載します。
2. 同じ変更で `docs/en/` の同名ファイルに反映します。ファイルを追加・移動するときは両言語でパスを揃え、ページ先頭に対訳へのリンクを置きます。
3. 両言語でコマンド、設定値、対応状況、リンク先を確認します。設定ファイルと設定例のコメントは英語に統一します。
4. [設定画面の Guide と Shader guide](../crates/axial-ui/src/pages.rs) は `guide/settings.md` の各節に直接リンクします。両言語でページのパスと見出し ID を維持します。見出しを変える場合は、その直前に `<a id="旧ID"></a>` を置き、リリース済みのアプリからも同じ節を開けるようにします。

## Updating the docs

Edit the Japanese source in `docs/jp/` first, then update the matching path in `docs/en/` in the same change. Maintain stability in `api.md` and the socket contract in `api/control.md`. Keep usage instructions in the guide and design decisions in the specifications. Link each page to its translation. Check commands, settings, support status and links in both languages. Write configuration comments in English.

[Guide and Shader guide in Axial Settings](../crates/axial-ui/src/pages.rs) link directly to sections of `guide/settings.md`. Keep the path and heading IDs stable in both languages. If you rename a heading, place `<a id="old-id"></a>` above it so released versions still open the same section.
