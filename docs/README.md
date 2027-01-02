# Axial

[日本語の目次](jp/index.md) · [English contents](en/index.md)

[ウィンドウの移動と配置 / Moving and arranging windows (43 s)](assets/axial-demo.mp4)

| 日本語 | English |
|---|---|
| [インストールと初回ログイン](jp/getting-started/install.md) | [Install and sign in](en/getting-started/install.md) |
| [World・Viewport・Seat](jp/concepts/world.md) | [Understand the desktop](en/concepts/world.md) |
| [ウィンドウを操作する](jp/controls/windows.md) | [Move and resize](en/controls/windows.md) |
| [設定を変える](jp/configuration/settings.md) | [Change settings](en/configuration/settings.md) |
| [他の端末から使う](jp/integrations/rd.md) | [Connect remotely](en/integrations/rd.md) |
| [キー早見表](jp/reference/keys.md) | [Key reference](en/reference/keys.md) |
| [API を選ぶ](jp/api/overview.md) | [Choose an API](en/api/overview.md) |
| [症状から調べる](jp/troubleshooting/problems.md) | [Troubleshoot](en/troubleshooting/problems.md) |
| [不具合報告と診断ログ](jp/troubleshooting/report.md) | [Report a bug](en/troubleshooting/report.md) |
| [開発と検証](jp/development/contributing.md) | [Build and contribute](en/development/contributing.md) |

## 更新手順

1. [日本語](jp/index.md)を書き、同じ変更で [英語](en/index.md)の同じパスを更新します。言語の切り替えには VitePress のメニューを使います。
2. 手順、値の定義、API 契約、設計判断を別々のページに置き、重複する説明は該当箇所へのリンクにします。Markdown は GitHub でそのまま読める形に保ち、設定例のコメントは英語で書きます。
3. [設定アプリ](../crates/axial-ui/src/pages.rs)が開く `guide/settings.md` の見出し ID は両言語で維持します。節を移したら元の見出しから移動先へリンクします。
4. [ビルドと検査](../plans/documentation.md)でリンク、画像、両言語の検索と切り替えを確認します。

## Updating the docs

Write Japanese first and update the corresponding English page in the same change. Use the VitePress menu to switch languages. Keep each procedure, value, API contract and design decision in one place. Use GitHub Markdown and English comments in configuration examples. Keep existing `guide/settings.md` anchors for the settings app and link moved sections to their new location. [Build and verify](../plans/documentation.md) before publishing.

[旧版 / Previous edition · 2adacf8](https://github.com/371tti/axial/tree/2adacf8cf14c78ef2dd526835073623b599e1083/docs)
