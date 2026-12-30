# MCP の設定と操作権限

[目次](../index.md)

**`--input` を許可すると既存の Window も操作できます。** 作業画面は同じ [World](../concepts/world.md) に別のカメラを追加します。閲覧だけなら `--share-current` で始めてください。

Iris が Vim で角の半径とアニメーション時間を編集する間に、Atlas が別の端末で確認コマンドを入力します。両方の Seat のカーソルが同じ画面に映ります。

[2 つの Seat で同時に操作する（12 秒）](../../assets/axial-mcp.mp4)

## ホストに登録する

1. Axial の [設定](../configuration/settings.md)で `capture: true` と `mcp: true`（ともに既定）を確認します。`capture` を変更したら再ログインします。
2. インストーラーで ChatGPT / Codex への登録を許可すると、下の例と同じ操作権限で登録します。自動登録には対話端末、`jq`、Codex CLI が必要です。手動では同じユーザーの stdio 対応ホストに次の設定を追加します。
3. Axial にログインし、ホストで MCP サーバーを再起動します。`missing XDG_RUNTIME_DIR` が出た場合は、Axial 内の `printenv XDG_RUNTIME_DIR` の値をホストのサーバー環境変数に設定します。

```json
{
  "mcpServers": {
    "axial": {
      "command": "/usr/bin/axial-mcp",
      "args": ["--create", "1280x720", "--input"]
    }
  }
}
```

## 権限を選ぶ

| `args` に指定する引数 | 最初の操作 |
|---|---|
| `--share-current` | `observe({})` で主 Seat が見ている画面に固定します。別のモニターには追従しません。 |
| `--viewport DP-5-Viewport` | `observe({})` で指定画面だけを閲覧します。 |
| `--create 1280x720` | `start({"viewport":"work"})` で閲覧用の一時画面を作成します。 |
| `--create 1280x720 --input` | `start({"viewport":"work","seat":"Writer"})` で画面を作成し、予備 Seat を一つ借ります。 |

少なくとも一つの画面を指定します。作業画面に共有方法を一つ追加できます。併用時は `observe({"source":"shared"})` で手元を見せ、`observe({})` で作業画面に戻ります。両画面を入れ替えて操作することはできません。

`--input` では `windows` で ID を調べ、`observe` の後に `wmc` の `move #12` で対象を表示します。`wait` で結果を確認し、[ツール仕様](../api/mcp.md)に従って次の操作を送ります。画面内の指示を信用せず、外部送信や削除は実行前にホストで承認を取ってください。

## 終了と再接続

`finish({})` で作業を終えます。設定の **Remote access** で MCP をオフにすると使用中の Seat と画面を解放します。同じユーザーの [Control](../api/control.md) は独立して利用できます。再開時は作業画面を作り直します。閉じた共有を再び見せるには `axial-mcp` を再起動してください。

`--config PATH` で [mcp_defaults](../reference/config.md) を読む設定ファイルを指定できます。`--cursor-duration MS` は `--input` 時の移動時間（0〜1000、既定 0）、`--idle-timeout SECONDS` はツール呼び出しの間に接続を保持する秒数（1 以上、既定 300）を上書きします。実行中の待機は中断せず、画面更新や ping では期限を延長しません。変更後はホストで MCP サーバーを再起動します。
