# ドキュメントの編集と公開（#133）

[日本語](../docs/jp/index.md)と[英語](../docs/en/index.md)の Markdown が GitHub と GitHub Pages の共通原稿。日本語を先に書き、同じ変更で対訳と双方の目次を更新する。[旧版](https://github.com/371tti/axial/tree/2adacf8cf14c78ef2dd526835073623b599e1083/docs)は移行前のコミットから参照できる。

## どこに書くか

読者が次にすることを見出しにする。操作には結果が分かれる条件と戻し方、API には権限・引数・結果・失敗時の扱い、設計には判断の理由を書く。同じ事実は一か所に置き、他の章から該当箇所に直接リンクする。

| 読者の目的 | 参照先 |
|---|---|
| 起動して最初の窓を開く | [はじめに](../docs/jp/getting-started/install.md) |
| 何が共有されるか知る | [基本概念](../docs/jp/concepts/world.md) |
| 名前で窓を呼ぶ | [操作](../docs/jp/controls/wmc.md) |
| 設定を試して保存する | [設定](../docs/jp/configuration/settings.md) |
| ほかのアプリや端末を接続する | [連携](../docs/jp/integrations/desktop.md) |
| WMC の文法、キー、設定値を引く | [早見表](../docs/jp/reference/wmc.md) |
| 外部から窓を動かす | [外部 API](../docs/jp/api/overview.md) |
| 症状から原因を絞る | [困ったとき](../docs/jp/troubleshooting/problems.md) |
| 実装を変えて検証する | [開発](../docs/jp/development/contributing.md) |

## リンクと動画

- GitHub で読める相対リンクを使う。[VitePress の設定](../docs/.vitepress/config.mjs)が `jp/controls/swap.md` を `/axial/jp/controls/swap/` に、リポジトリ内のソースを GitHub の `master` へのリンクに変換する。サイドバーの表示名は各ページの先頭の H1、順番は各言語の目次に従う。
- [設定アプリ](../crates/axial-ui/src/pages.rs)が開く [日本語](../docs/jp/guide/settings.md)・[英語](../docs/en/guide/settings.md)の旧見出し ID を保持する。節を動かす場合はリンク先を更新する。
- [操作例](../docs/jp/controls/windows.md)の直後に、操作名を付けた MP4 の相対リンクだけを独立した段落に置きます。比較する 2 本は同じ段落に並べます。VitePress は動画を本文に埋め込み、再生前には[収録時に生成した画像](../tools/record/README.md)を表示します。日英で同じ素材を使います。

## ビルドと検査

Node.js 24 と npm を使う。リポジトリのルートで実行する。

```sh
cd docs
npm ci --ignore-scripts
npm run build
npm run check
npm run preview -- --port 4197
```

検査対象は原稿の相対リンクと見出し、対訳、設定アプリのリンク、生成 HTML の参照先。更新したページは [プレビュー](http://localhost:4197/axial/) で開き、検索、言語切り替え、狭い画面での操作も確かめる。生成先 `docs/.vitepress/dist/` はコミットしない。

## 公開

[文書 CI](../.github/workflows/docs.yml) は `dev` への push とプルリクエストで生成・検査する。[本体 CI](../.github/workflows/dev.yml) の同期とは独立している。

初回は GitHub の **Settings → Pages → Source** を **GitHub Actions** にする。同期後、**Actions → Axial documentation → Run workflow** で `master` を選ぶ。手動実行した `master` の生成・検査が成功した場合だけ Pages に公開する。
