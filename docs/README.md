# Axial ドキュメント / Documentation

## 利用ガイド / User guides

| 日本語 | English |
|---|---|
| [インストール](jp/guide.md) · [最初の操作](jp/guide.md#最初の操作) | [Install Axial](en/guide.md) · [First login](en/guide.md#first-login) |
| [ウィンドウ操作](jp/guide/controls.md) · [矢印キー](jp/guide/controls.md#矢印キーの早見表) · [マウス](jp/guide/controls.md#マウス操作) | [Window controls](en/guide/controls.md) · [Arrow keys](en/guide/controls.md#arrow-key-reference) · [Mouse](en/guide/controls.md#mouse-controls) |
| [コマンドパレットで探す・並べる](jp/guide/controls.md#wmc) | [Find and arrange windows with WMC](en/guide/controls.md#wmc) |
| [設定画面](jp/guide/settings.md) · [キー割り当て](jp/guide/settings.md#ショートカット) · [設定ファイル](jp/guide/settings.md#設定ファイルの選び方) | [Settings](en/guide/settings.md) · [Shortcuts](en/guide/settings.md#shortcuts) · [Configuration files](en/guide/settings.md#choosing-a-configuration-file) |
| [日本語入力](jp/guide/settings.md#キーボードと日本語入力) · [DMS](jp/guide/settings.md#dux-modular-shelldmsの設定例) · [複数画面](jp/guide/settings.md#複数の物理出力) | [Keyboard and IME](en/guide/settings.md#keyboard-and-japanese-input) · [DMS](en/guide/settings.md#dux-modular-shell-dms-example) · [Displays](en/guide/settings.md#multiple-physical-outputs) |
| [画面共有とスクリーンショット](jp/guide/sharing.md) | [Screen sharing and screenshots](en/guide/sharing.md) |
| [Viewport と Seat](jp/guide/viewport.md) · [AI から操作する](jp/guide/viewport.md#axial-mcp) | [Viewports and seats](en/guide/viewport.md) · [Control Axial with MCP](en/guide/viewport.md#axial-mcp) |
| [リモートデスクトップ](jp/guide/remote-desktop.md) · [接続設定](jp/guide/settings.md#リモートアクセス) | [Remote desktop](en/guide/remote-desktop.md) · [Remote access settings](en/guide/settings.md#remote-access) |
| [既知の問題と回避策](jp/guide/workarounds.md) | [Known issues and workarounds](en/guide/workarounds.md) |

## 開発者向け / Development

| 日本語 | English |
|---|---|
| [設計仕様と分野別の目次](jp/architecture.md) | [Architecture and specifications](en/architecture.md) |
| [Wayland API 対応表](jp/wayland-api.md) | [Wayland protocol support](en/wayland-api.md) |
| [描画と入力の動作確認](jp/guide/testing.md) | [Testing rendering and input](en/guide/testing.md) |

## 更新手順

1. まず `docs/jp/` を更新します。利用手順は `guide.md` と `guide/`、設計上の決定は `architecture.md` と分野別仕様に記載します。
2. 同じ変更で `docs/en/` の同名ファイルに反映します。ファイルを追加・移動するときは両言語でパスを揃え、ページ先頭に対訳へのリンクを置きます。
3. 両言語でコマンド、設定値、対応状況、リンク先を確認します。設定ファイルと設定例のコメントは英語に統一します。

## Updating the docs

Edit the Japanese source in `docs/jp/` first, then update the matching path in `docs/en/` in the same change. Keep usage instructions in the guide and design decisions in the specifications. Link each page to its translation. Check commands, settings, support status and links in both languages. Write configuration comments in English.
