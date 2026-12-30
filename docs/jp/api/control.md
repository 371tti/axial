# Control API v1

[English](../../en/api/control.md) · [API と安定性](../api.md) · [Viewport と Seat](../guide/viewport.md)

[Experimental](#experimental) より前の節は **Stable** です。ローカルの Unix ストリームソケットに接続します。すべて同じユーザーの同じ World にアクセスします。独立した Viewport からも既存の Window を操作できます。

ここで説明するのは通常のユーザーセッションです。[ログイン画面](../guide/greeter.md) では公開 Control API は使えません。RD を有効にしたときだけ、Axial が起動した RD サーバーに限って専用の操作を許可します。

## 接続

読み取り専用の接続で現在の画面を調べる例です。Axial 内で実行してください。

```python
import os, socket

with socket.socket(socket.AF_UNIX) as sock:
    sock.settimeout(5)
    sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "axial-seat0.sock"))
    with sock.makefile("rb") as replies:
        sock.sendall(b"api\n")
        if replies.readline() != b"OK 1\n":
            raise RuntimeError("Axial Control v1 required")
        sock.sendall(b"info\n")
        print(replies.readline().decode().strip())
```

| `$XDG_RUNTIME_DIR/` 内の接続先 | 利用条件と権限 |
|---|---|
| `axial-seat0.sock` | `capture: true` で有効。手元のアクティブな画面の `info` と `capture` のみ。ヘッドレスの `--agent seat0` は入力も可能 |
| `axial-NAME.sock` | `--agent NAME` で作った追加 Seat。同名の Viewport に割り当て済み |
| `axial-pool.sock` | `preallocated_seats` が 1 以上のとき予備 Seat を借用。`claim NAME` の成功後は未割り当ての追加 Seat |
| `axial-views.sock` | `capture: true` で有効。Seat を借りずに `list` と[取得用の拡張](#experimental)を利用 |

- どの接続も `api` に `OK 1` と応答します。`claim` の前でも確認できます。製品バージョンとは独立です。
- UTF-8 で 1 行 1 要求、末尾の LF 込みで最大 24128 バイトです。1 件ずつ応答を読み切ってください。不正な UTF-8 や上限超過で切断されます。
- 通常は `OK` と任意の値、失敗時は `ERR` と理由を空白で区切り、LF で終えます。行末の余分な空白は無視してください。エラー文は診断用です。応答前に切れた場合、入力などを自動再送しないでください。
- 1 Seat につき 1 接続です。空きがなければ切断されます。入力可能な接続を切断すると押下を解除し、借りた Seat は返却します。読み取り専用の接続を閉じても、手元の押下状態、フォーカス、ドラッグは維持されます。物理画面のロック中は該当する画面の取得・入力・割り当てを拒否し、一覧から除きます。
- 新しい名前は ASCII の英数字・`_`・`-` で 1〜32 文字。割り当て済みの名前と ID はセッション内の識別に使い、次の起動に持ち越さないでください。

## Seat と Viewport

`claim alice` → `create work` → `attach work` → `info` → `detach` → `destroy work` をプールの同じ接続で実行できます。複数 Seat でカメラを共有すると、カメラの変更が全員に反映されます。

| 要求 | 結果 |
|---|---|
| `claim NAME` | プール専用。既存 Seat 名や利用中の名前と重複しない名前を選択。成功時は `OK reserved-1` など。失敗時は別名で再試行可能 |
| `list` | 空白区切りの Viewport 名。追加 Seat は割り当て前でも利用可能 |
| `create NAME` | 主画面と同じ解像度の仮想 Viewport を作成し ID を返す。入力先は変わらない。切断後も残る |
| `attach NAME` / `detach` | 追加 Seat の入力先を選択・解除。押下中や Grab 中は失敗 |
| `destroy NAME` | Seat・取得処理が使っていない仮想 Viewport を削除。Window は残る |
| `capture` / `capture NAME` | カーソル込みの合成画像。名前を指定すると割り当てなしでも取得でき、入力先は変わらない。読み取り専用の seat0 は名前指定不可 |

`capture` の成功応答は `BGRA8 WIDTH HEIGHT FRAME_ID\n` に続く `幅 × 高さ × 4` バイトです。左上から右へ、上の行から順に BGRA 各 8 ビット、行末のパディングなし。画像の後に改行はありません。Frame ID は物理画面での表示完了を示しません。

## 状態と座標

割り当て済みの Seat で使います。`viewports` と `windows` は追加 Seat 用です。World は右・上が正で負の座標も使えます。矩形は `[[左,下],[幅,高さ]]`。ポインターは倍率適用後の画像の左上から右・下が正です。

| 要求 | `OK` の後に続く値 |
|---|---|
| `info` | `幅 高さ ポインターX ポインターY World左 World下 倍率 フォーカス中のWindowID`。左下は等倍時の位置。フォーカスなしは 0 |
| `viewports` | JSON 配列。各要素に `name`、物理出力かを示す `physical`、画像寸法 `size`、等倍時の左下 `origin`、倍率 `zoom`、倍率適用後の World 矩形 `visible` |
| `windows` | JSON オブジェクト。等倍の World 矩形 `view`、グリッド寸法 `grid`、最小化を含む背面から前面順の `windows`。各 Window の `min` と `max` はピクセル寸法。タイトルなどはアプリ由来の文字列 |

`windows` の応答例です。位置はアニメーションの到達点です。

```json
{"view":[[0,0],[1280,720]],"grid":[16,16],"windows":[
  {"id":12,"app":"editor","title":"Notes","rect":[[0,0],[640,720]],"minimized":false,"min":[1,1],"max":[2147483647,2147483647]}
]}
```

## カメラと入力

カメラ操作は割り当て済みの追加 Seat で行います。`move` はポインターを移動します。ウィンドウにフォーカスする操作は `wmc move #12` です。

| 要求 | 動作 |
|---|---|
| `view X Y` / `pan DX DY` | 等倍矩形の左下を整数の World 座標または差分で指定。グリッドに丸めた結果は `info` で確認 |
| `zoom SCALE` | 画面中央を基準に 0.05〜20 倍。1 で等倍 |
| `move X Y` / `motion DX DY` | 画像内の絶対位置または相対移動量。小数可。絶対位置は右端・下端を含まない |
| `button CODE down` / `button CODE up` | evdev の 272〜287。左 272、右 273 |
| `key CODE down` / `key CODE up` | evdev の 1〜767。A は 30。キー・ボタンとも押下と解放は対で送る |
| `scroll DX DY` | 水平・垂直のホイール刻み数。各軸 −1000〜1000 の整数、右・下が正 |

## Experimental

- `wmc COMMAND` は割り当て済みの追加 Seat で [WMC](../wmc.md) を実行します。ローカルパネル専用のセッション操作は拒否します。応答の JSON に移動先の World 矩形 `destination`（該当しない場合は `null`）と配置結果 `tiles`（`id` と `rect` の配列、空き領域の `id` は `null`）を返します。
- `axial-views.sock` の `current` は手元のアクティブな画面、`open NAME` は指定画面を開きます。`create NAME WIDTHxHEIGHT` は GPU の上限内で一時 Viewport を作ります。末尾の `mcp` / `rd` は作成元のアイコン用で、入力権限を付与しません。
- 成功時は `recvmsg` で先頭の 1 バイト `F` と `SCM_RIGHTS` の Wayland 接続 FD を受け取り、続けて `ID wl_output名 WIDTHxHEIGHT GENERATION NAME` の 1 行を読みます。この接続には対象出力だけが見えます。`ext-image-copy-capture-v1` で取得し、利用後は接続を閉じます。一時 Viewport は最後の取得・Seat 利用が終わると消えます。
- 画像と入力先を対応させるには別途追加 Seat で `target ID GENERATION attach NAME` を送り、以降の `info`、`windows`、`viewports`、`wmc`、カメラ・入力要求にも同じ接頭辞を付けます。対象や世代が変わると拒否されます。名前だけで再接続しないでください。
- `target ID GENERATION text JSON_STRING` は対象 Seat の有効な text-input-v3 入力欄に文字列を確定します。NUL を含まない UTF-8 で 1〜4000 バイトです。

## 旧形式からの移行

`api` 導入前に `windows` の WM 内部状態や `wmc` の配置計画を読んでいたクライアントは、上記の JSON に切り替えてください。`revision`・`initial_position`・`kind` などの内部フィールドは返しません。Axial 本体と MCP・RD は一緒に更新してください。
