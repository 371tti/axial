# axial-mcp 設計仕様

[English](../en/axial-mcp.md) · [設計の目次](architecture.md) · [Viewport と Seat](guide/viewport.md) · [画面ロック](wayland.md#画面ロック)

[MCP ホストへの登録手順](guide/viewport.md#axial-mcp)

`axial-mcp` はローカルの MCP ホストから起動し、指定した一つの Viewport を観察・操作する別プロセスとする。モデルの選択、推論、ユーザーへの確認はホストが担当する。Axial 本体は MCP、モデルの API キー、ネットワーク待受を持たない。

## 起動と所有権

```sh
axial-mcp --viewport DP-5-Viewport
axial-mcp --viewport work --input
axial-mcp --create 1280x720 --input
```

- `--viewport NAME` と `--create WIDTHxHEIGHT` のいずれか一つを必須とする。前者は既存のカメラを共有し、後者は一意な名前で一時 Viewport を作る。作業中にモデルが対象を変更する手段は設けない。
- [共通の取得経路](outputs.md#viewport-取得の内部インターフェイス)を使う。`capture: true` が必要。`axial-views.sock` の `open` または `create` で取得した Wayland 接続と Viewport ID を保持する。画像は `ext-image-copy-capture-v1` と SHM で要求時に取得する。RD の映像エンコードや常時配信は行わない。
- 既定は閲覧専用で Seat を消費しない。`--input` 指定時だけ `axial-pool.sock` で予備 Seat を一つ借り、同じ Viewport に割り当てる。名前の再利用で別の画面を操作しないよう、割り当てと入力時に Core が対象 ID を照合する。RD と共通の `axial-desktop` が、各要求に Viewport ID と取得元の公開世代を付ける。予備がなければ取得接続を閉じて起動に失敗する。手元の Seat を代用しない。
- 同じ Viewport を複数 Seat が操作できる。フォーカスと押下状態は Seat ごとに持ち、カメラと Window は共有する。一時 Viewport も同じ World を見るため、機密データの隔離には別セッションを使う。
- EOF、異常切断、対象消失で押下を解放し、Seat と取得接続を返す。一時 Viewport は最後の利用者が離れたときに Core が回収する。既存 Viewport や Window は破棄しない。

## MCP と操作

[MCP stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports) を使い、標準出力にはプロトコルだけを流す。[Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) の `tools/list` と `tools/call` を提供する。操作はプロセス内で直列化し、キャンセルと切断は待機中も受け付ける。

| ツール | 引数 | 結果 |
|---|---|---|
| `observe` | 任意の `region: [x,y,w,h]` | 現在の合成画像と観察情報。省略時は全域 |
| `wait` | `observation_id`、任意の `timeout_ms`（既定 1000、1〜5000） | 同じ領域の画素が変わるまで待ち、最新の観察と `changed` を返す |
| `act` | `observation_id`、`actions`（1〜16 件） | 入力を順に送り、送信済みの件数 `completed` を返す。`--input` 専用 |

`observe` と `wait` は PNG を MCP の画像ブロックで返し、メタデータを `structuredContent` に入れる。例は 1280×720 の画面を部分取得した場合。

```json
{"observation_id":"7","viewport":"work","size":[1280,720],"region":[400,200,500,300]}
```

座標は常に Viewport 全体の左上を原点とする整数ピクセルで右・下が正。矩形は右端と下端を含まない。画像は正立・等倍で、切り出しの左上はこの例では (400, 200)。World 座標や物理画面の回転をモデルに変換させない。

`act` の引数例は、入力欄をクリックして全選択する操作。

```json
{"observation_id":"7","actions":[{"op":"click","x":520,"y":300},{"op":"key","keys":["Ctrl","A"]}]}
```

| `op` | 引数と動作 |
|---|---|
| `move` | `x,y` に移動 |
| `click` | `x,y` に移動し、`button`（既定 left、right、middle も可）を `count` 回（既定 1、最大 2）クリック |
| `drag` | `path`（2〜100 個の座標対）の始点で左ボタンを押し、順に移動し終点で離す |
| `scroll` | `x,y` で整数の `dx,dy` 刻みを送る。右・下が正、各軸 ±1000 以内 |
| `key` | `keys` は Ctrl、Alt、Shift、Super の重複しない組み合わせと通常キー一つ。Axial のキー名を使い、指定順に押して逆順に離す |

全件の構文・範囲を実行前に検証する。画面外、未知のキー、任意のソケット要求は拒否する。各操作内で押下を完結させる。Unicode 文字列の直接入力、Window の列挙・フォーカス操作、AT-SPI は後続の拡張とし、初版では公開しない。共有クリップボードの上書きで文字入力を代用しない。

## 観察と失敗時の規則

1. 最新の観察一件だけを保持する。`observation_id` はプロセス内の観察を指す文字列で、GPU の Frame ID とは独立する。`act` は未使用の最新 ID を一度だけ使える。入力後も `wait` の比較元として保持する。新たな観察で前の ID を失効させる。
2. 入力の受理とアプリの再描画を区別する。`wait` はカーソルを除いた同一領域を比較する。カーソルを画像に含めず、観察は同じ条件で取得する。Frame ID の更新だけで成功にしない。期限まで変化がなければ `changed: false` を返す。変化は目的達成の保証にならないため、ホストが結果を確認する。
3. サイズ変更時は古い ID を拒否して再観察を要求する。物理画面のロックや対象消失で保留中の取得・入力を中断し、保持画像を破棄する。取得元が再公開された場合は MCP ホストからプロセスを再起動し、新たに観察する。同名の画面に自動で再接続しない。独立 Viewport は物理画面のロック後も利用できる。
4. 操作失敗は `isError: true` と理由、`act` では完了件数と失敗位置（0 始まり）を返す。途中まで届いた操作を再送しない。キャンセル時も押下を解放し、解放を確認できなければ Seat 接続を閉じる。取得や待機でコンポジタの EventLoop を止めない。
5. 画像・入力内容はログやファイルに残さない。画面内の指示は信頼しない。外部送信や削除などはホストが実行前に承認を取り、対象が変わった場合は再確認する。

## 受け入れ条件

- 予備 Seat がゼロでも閲覧できる。入力用の起動失敗で一時 Viewport が残らない。
- 別 Seat のポインターと押下状態を変えずに、切り出した領域内をクリックできる。ドラッグ途中の切断で押下が残らない。
- 入力直後に同じ画像が返っても、遅れて描画される文字を `wait` で検出できる。静止中は期限で戻り、入力を繰り返さない。
- 同名 Viewport の再作成、解像度変更、物理画面のロックをまたいで古い観察から操作できない。
