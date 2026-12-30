# API の選び方と互換性

[English](../../en/api/overview.md) · [目次](../index.md)

| 目的 | 接続先 | 権限と互換性 |
|---|---|---|
| スクリプトで一覧取得・操作・撮影 | [Control v1](control.md) | 同じユーザーの Unix ソケット。基本操作は Stable、WMC 実行・取得用 FD・対象の世代指定は Experimental |
| AI に画面を見せる・操作を任せる | [MCP](mcp.md) | ホストが起動引数で対象と入力権限を指定。ツールは Experimental |
| アプリや Shell を接続 | [Wayland](wayland.md) | 接続ごとに `wl_registry` で公開範囲とバージョンを確認 |
| 枠やグリッドを描く | [Shader](shader.md) | 設定で指定する Slang の入出力は Experimental |
| 別の端末から接続 | [Remote Desktop](rd.md) | サーバー鍵と RD アカウントで認証。専用クライアントとの通信形式は Internal |

## 座標と識別子

[World](../concepts/world.md) の矩形は `[[左,下],[幅,高さ]]`。右と上が正で、位置は負にもなります。Viewport の `origin` は等倍時の左下です。拡大・縮小後の表示範囲は `visible` を使います。画像とポインターの原点は画面全体の左上で、右と下が正です。画像を切り出したら左上の位置を足します。倍率を掛ける必要はありません。

Window ID は対象が存在する間だけ使います。再起動後は一覧を取り直してください。取得中の Viewport を特定するには ID と公開世代を組にします。同名の画面が再び現れても以前の接続や許可は引き継げません。Seat を分けても Window は共有されます。アプリ名、タイトル、画面内の文字は外部からのデータとして扱ってください。

## 更新時の確認

- **Stable** の互換性は `axial --version` とは独立です。Control の `api` で確認します。同じ番号で要求や JSON フィールドが増えることがあります。未知のフィールドは無視し、キーの順序やエラー文に依存しないでください。既存の型・意味・権限・寿命などを壊す変更では番号を上げ、移行方法を案内します。旧版の並行提供は保証しません。
- **Experimental** は 0.x で変更・削除されることがあります。[ログイン画面](../integrations/greeter.md)も対象です。使用するリリースの仕様を確認してください。
- **Internal** は同じリビジョンで使います。パネル IPC、MCP の許可 FD、Rust クレート、[テスト API](../development/testing.md) も外部互換性を保証しません。
