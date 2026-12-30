# MCP ツール仕様

[目次](../index.md)

[ホストに登録](../integrations/mcp.md)した `axial-mcp` と stdio で通信します。ツールは [Experimental](overview.md) です。初期化と `tools/list` ではまだ Seat や画面を確保しません。起動引数で公開されたツールを `tools/call` で直列に呼びます。以下は `params` の例です。

```json
{"name":"start","arguments":{"viewport":"work","seat":"Writer"}}
```

## ツールと権限

引数は JSON オブジェクトです。引数がなければ `{}` を送ります。表で `?` が付いた引数は省略できます。未知の引数は拒否されます。結果は `structuredContent` に入ります。

| ツール | 引数 | 結果 |
|---|---|---|
| `start` | `viewport`、`size?`、`seat`（入力時は必須、閲覧時は省略） | `--create` 専用です。作業画面の `source`、`viewport`、`seat`、実寸 `size` を返します。 |
| `observe` | `source?`、`region?` | カーソルを除いた PNG の画像ブロックと観察情報 |
| `wait` | `observation_id`、`timeout_ms?`（整数 1〜5000、既定 1000） | 同じ領域の画素が変わるか期限に達すると、新しい観察と真偽値 `changed` を返します。 |
| `finish` | なし | 両画面の取得を終了し、Seat・押下・画像・観察 ID を解放して `{"finished":true}` を返します。Window は残ります。 |
| `viewports` | なし | ここから下の 5 件は `--input` 専用です。`work` に作業画面名、`viewports` に [Control の配列](control.md)を返します。 |
| `windows` | なし | [Control](control.md) と同じ `view`、`grid`、`windows` を返します。どちらの一覧も観察 ID を消費しません。 |
| `viewport` | `observation_id` と `origin`、`delta`、`zoom` のどれか一つ | 操作後の `camera` の中身 |
| `wmc` | `observation_id`、`command`（[WMC](../reference/wmc.md) 1 行） | [Control の配置結果](control.md#experimental) |
| `act` | `observation_id`、`actions`（1〜16 件） | 指定順に入力し、完了件数 `completed` を返します。 |

`--create` なら最初に `start` を呼びます。`viewport` は新規名、`seat` はカーソルに表示する利用名で、どちらも ASCII 英数字・`-`・`_` で 1〜32 文字です。重複したら別名で再試行します。`size` は正の整数の `[幅,高さ]` で長辺 3840、短辺 2160 までです。省略時は起動引数の寸法です。奇数も使えます。GPU や Seat が不足すると作成に失敗します。

## 画面取得と入力座標

`observe` の `source` は `work`（作業画面）か `shared`（ホストが選んだ閲覧専用画面）です。省略時は作業画面を優先し、共有だけなら `start` を省いて `observe({})` から始めます。`region` は画面内の整数 `[左,上,幅,高さ]` で幅と高さは正、省略時は全域です。閲覧専用では `seat` は `null` で `camera` はありません。フォーカスがなければ `focused_window` は `null` です。

```json
{"source":"work","viewport":"work","seat":"Writer","size":[1280,720],"region":[400,200,500,300],"observation_id":"7","camera":{"origin":[0,0],"zoom":1,"pointer":[640,360],"focused_window":12}}
```

1. 上の画像内の (120,100) をクリックするには、切り出し位置を足して次の `act` を送ります。座標は画面全体の左上基準です。
2. `wait({"observation_id":"7"})` で描画を確認します。変化がなくても `changed: false` と新しい ID を返します。変化した内容が目的どおりか画像で確認してください。
3. 作業画面と共有画面を通じ、最新の文字列 ID だけが有効です。作業画面の ID は `act`、`viewport`、`wmc` のいずれかに一度だけ使え、その後も `wait` に使えます。共有の ID は `wait` 専用です。共有を見た後は作業画面を取り直します。

```json
{"name":"act","arguments":{"observation_id":"7","actions":[{"op":"click","x":520,"y":300},{"op":"key","keys":["Ctrl","A"]}]}}
```

Window の ID が分かれば `wmc` の `command` に `move #12` を指定して表示・フォーカスします。カメラを動かす場合、`origin` は等倍時の左下、`delta` は差分です。どちらも [World](overview.md) の整数座標対で、グリッドに丸められます。`zoom` は画面中央を基準とする絶対倍率で、0.05〜20 を指定できます。画像 W×H、倍率 z で点 (x,y) を中央に寄せる `delta` は `[(x-W/2)/z,(H/2-y)/z]` を整数に丸めます。中央の World 領域 w×h を収める倍率の目安は `min(W/w,H/h)` です。

## actions の各要素

`op` と表の引数を指定します。画面内の整数ピクセルを使い、右端・下端は含めません。時間は整数ミリ秒です。

| `op` | 引数と動作 |
|---|---|
| `move` | `x,y` へ移動します。`duration_ms?` は 0〜1000 で、既定値はホストの設定に従います。0 で即座に移動します。 |
| `click` | `x,y` に移動します。`button?` は `left`（既定）・`right`・`middle`、`count?` は 1（既定）か 2 です。単発のみ `duration_ms?` で保持時間を 0〜10000（既定 0）に指定できます。 |
| `drag` | `path` は `[x,y]` 2〜100 点の配列です。始点で左ボタンを押し、終点で離します。 |
| `scroll` | `x,y` で整数の `dx,dy` を各 −1000〜1000 刻み送ります。右・下が正です。 |
| `key` | `keys` には `Ctrl`・`Alt`・`Shift`・`Super` と通常キー最大一つを、重複なしで計 1〜5 個指定します。`state?` は `tap`（既定、順に押して逆順に解放）・`down`・`up` です。`tap` のみ `duration_ms?` で保持時間を 0〜10000（既定 0）に指定できます。 |
| `text` | `text` を [Control の文字入力](control.md#experimental)で確定します。クリック後はアプリが入力欄を有効にしてから別の呼び出しで送ります。 |

`down` は次の呼び出しにも残るので、新しい観察から `up` を送ります。全件を事前検証し、二重押下や未押下の解放は拒否します。

## 失敗と終了

ツールエラーは `isError: true` と `reason` を確認します。`act` の検証・送信エラーでは `completed` と 0 始まりの `failed_index` も返ります。送信済みの操作は戻せないため、途中失敗・キャンセル後は状態を取り直してください。

完了・中断時に `finish({})` を呼びます。無操作期限、MCP 無効化、切断でも作業資源は解放されます。作業画面は再度 `start` で作成します。ロックや対象消失で失った共有、使用済みの共有許可にはホストからプロセスの再起動が必要です。
