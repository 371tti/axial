# Axial ドキュメント / Documentation

## 利用ガイド / User guides

| 日本語 | English |
|---|---|
| [インストールと最初の操作](jp/guide.md) | [Installation and first steps](en/guide.md) |
| [ウィンドウ操作とコマンド](jp/guide/controls.md) | [Window controls and commands](en/guide/controls.md) |
| [矢印キーの早見表](jp/guide/controls.md#矢印キーの早見表) · [マウス操作](jp/guide/controls.md#マウス操作) · [WMC](jp/guide/controls.md#wmc) | [Arrow keys](en/guide/controls.md#arrow-key-reference) · [Mouse controls](en/guide/controls.md#mouse-controls) · [WMC](en/guide/controls.md#wmc) |
| [キー・画面・パネルの設定](jp/guide/settings.md) | [Shortcuts, displays and panels](en/guide/settings.md) |
| [画面共有とスクリーンショット](jp/guide/sharing.md) | [Screen sharing and screenshots](en/guide/sharing.md) |
| [リモートデスクトップ](jp/guide/remote-desktop.md) | [Remote desktop](en/guide/remote-desktop.md) |
| [Viewport・Seat・MCP](jp/guide/viewport.md) | [Viewports, seats and MCP](en/guide/viewport.md) |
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
