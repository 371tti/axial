# Control API v1

[目次](../index.md)

次の例は Axial 内で手元の画面情報を読みます。`capture: true` が必要です。[ログイン画面](../integrations/greeter.md)では公開ソケットを利用できません。

```python
import os
import socket

with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
    sock.settimeout(5)
    sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "axial-seat0.sock"))
    with sock.makefile("rb") as replies:
        sock.sendall(b"api\n")
        if replies.readline() != b"OK 1\n":
            raise RuntimeError("Axial Control v1 required")
        sock.sendall(b"info\n")
        line = replies.readline()
        if not line.endswith(b"\n") or not line.startswith(b"OK "):
            raise RuntimeError(line or "disconnected")
        print(line.decode().split()[1:])
```

## 接続と応答

[Experimental](#experimental) より前の要求は [Stable](overview.md) です。ソケットは本人所有で他のユーザーがアクセスできない `$XDG_RUNTIME_DIR` にあります。

| ソケット | 条件と操作 |
|---|---|
| `axial-seat0.sock` | `capture: true` で手元のアクティブ画面の `info` と `capture` が使えます。`--headless` と `--agent seat0` を併用すると入力、`list`、名前指定の取得もできます。 |
| `axial-NAME.sock` | `--agent NAME` で追加した Seat に接続します。初期状態では同名の仮想 Viewport に割り当てられています。 |
| `axial-pool.sock` | `preallocated_seats` が正なら接続時に予備 Seat を確保します。`claim` 後は未割り当ての追加 Seat として使えます。 |
| `axial-views.sock` | `capture: true` で Seat を借りずに `list` と取得用の拡張を使えます。 |

すべての接続で `api` に `OK 1` を返します。番号が合わない場合は操作を中止してください。Seat ごとに同時接続は一つです。空きがないと切断されます。入力接続の切断で押下を解除し、借用した Seat は返却します。閲覧接続の切断では手元の操作を維持します。

- 要求は UTF-8 の 1 行で、終端の LF を含めて最大 24,128 バイトです。UTF-8 が不正な場合や上限を超えた場合は切断されます。
- 1 件ずつ送信し、応答を読み切ります。通常は `OK` と任意の値、失敗は `ERR 理由` の 1 行です。区切りは空白、行末の空白は無視できます。途中で切れた場合は送った操作を自動再送せず、状態を確認してください。
- ソケットにイベント通知はありません。変更は再照会します。継続取得には下記の Wayland 接続が使えます。[物理画面のロック](../integrations/sharing.md)中は対象を一覧から除外し、割り当て・入力・取得を拒否します。

## 追加 Seat と画面の管理

新しい名前は ASCII 英数字・`-`・`_` で 1〜32 文字です。`--agent` には取得有効時の `views`、プール有効時の `pool` と `reserved-` で始まる名前を使えません。プールの同じ接続で以下を上から順に送り、各行で成功を確認します。

```text
claim Writer
create work
attach work
info
detach
destroy work
```

| 要求 | 成功時の結果と制約 |
|---|---|
| `claim NAME` | プール専用です。実際の Seat 名（例 `reserved-1`）を返します。既存名・使用中の利用名と重複したら別名で再試行してください。 |
| `list` | Viewport 名を空白区切りで返します。割り当て前にも使えます。 |
| `create NAME` | 主画面と同じ寸法の仮想画面を作り、ID を返します。切断しても画面は残り、入力先は変わりません。 |
| `attach NAME` / `detach` | 入力先を指定・解除します。キーやボタンの押下中や Grab 中は使えません。 |
| `destroy NAME` | Seat や画面取得が使っていない仮想画面を削除します。Window は残ります。 |
| `capture` / `capture NAME` | カーソルを含む合成画像を取得します。名前を指定すると未割り当てでも取得でき、入力先は変わりません。 |

`capture` の成功時だけ `BGRA8 WIDTH HEIGHT FRAME_ID\n` の直後に `WIDTH × HEIGHT × 4` バイトを読みます。各画素は BGRA 各 8 ビットで、左上から右へ、行は上から下へ並びます。行末の余白も画像末尾の改行もありません。Frame ID は出力への表示完了を保証しません。

## 状態

割り当て済みの Seat で使います。[座標系](overview.md)を参照してください。

| 要求 | `OK` に続くデータ |
|---|---|
| `info` | `幅 高さ ポインターX ポインターY World左 World下 倍率 フォーカス中のWindowID` の順です。World 座標は等倍基準で、フォーカスがなければ ID は 0 です。 |
| `viewports` | 追加 Seat 専用の JSON 配列です。各要素に `name`、物理出力かを示す `physical`、画像寸法 `size`、`origin`、倍率 `zoom`、表示矩形 `visible` が入ります。 |
| `windows` | 追加 Seat 専用です。等倍矩形 `view`、グリッド寸法 `grid`、最小化したものも含む背面から前面順の `windows` を返します。`rect` はアニメーションの到達点、`min` と `max` はピクセル寸法です。 |

`windows` の JSON の例です。

```json
{"view":[[0,0],[1280,720]],"grid":[16,16],"windows":[
  {"id":12,"app":"editor","title":"Notes","rect":[[0,0],[640,720]],"minimized":false,"min":[1,1],"max":[2147483647,2147483647]}
]}
```

## カメラと入力

カメラ操作は追加 Seat 専用です。同じ画面を見る全員に反映されます。

| 要求 | 引数と効果 |
|---|---|
| `view X Y` / `pan DX DY` | 等倍矩形の左下を World の整数座標または差分で指定します。グリッドに丸めた結果は `info` で確認できます。 |
| `zoom SCALE` | 中央を保って 0.05〜20 倍にします。1 で等倍に戻します。 |
| `move X Y` / `motion DX DY` | 画像内の絶対位置または相対移動量を小数で指定できます。右端・下端は範囲外です。差分の絶対値は各軸 2147483647 以下です。 |
| `key CODE STATE` | evdev の 1〜767（A は 30）を使います。`STATE` は `down` と `up` を対で送ります。 |
| `button CODE STATE` | evdev の 272〜287（左 272、右 273）を使います。押下と解放は `key` と同じです。 |
| `scroll DX DY` | 各軸 −1000〜1000 の整数で刻み数を指定します。右・下が正です。 |

## Experimental

割り当て済みの追加 Seat から `wmc move #12` を送ると Window 12 にフォーカスします。`wmc COMMAND` は [WMC](../reference/wmc.md) 1 行を実行し、`OK` に続けて JSON を返します。`destination` は移動先の World 矩形または `null`、`tiles` は `id` と `rect` の配列です。空き領域の `id` は `null` です。ローカルパネル専用操作は拒否されます。

取得対象と入力先を一致させるには次の順で接続します。

1. `axial-views.sock` に `current`（手元のアクティブ画面）、`open NAME`、または `create NAME WIDTHxHEIGHT` を送ります。`create` は GPU の上限内で一時画面を作ります。末尾に付けられる `mcp` / `rd` は作成元の表示用で、入力権限は付きません。
2. `recvmsg` で先頭 1 バイトを受けます。`E` なら残りを読んで `ERR` として処理します。成功時は `F` と `SCM_RIGHTS` の Wayland 接続 FD、続けて `ID OUTPUT WIDTHxHEIGHT GENERATION NAME` の 1 行です。FD から見える対象の `wl_output` で [ext-image-copy-capture-v1](wayland.md) を使います。
3. 別の追加 Seat 接続で `target ID GENERATION attach NAME` を送り、`info`、`viewports`、`windows`、`wmc`、カメラ・入力にも同じ接頭辞を付けます。ID または世代が変わると拒否されます。
4. 文字の確定には `target ID GENERATION text "日本語"` のように JSON 文字列を一つ送ります。復号後の長さは UTF-8 で 1〜4000 バイトです。NUL は含められません。フォーカス先に有効な `text-input-v3` がない場合や IME 変換中などは失敗します。
5. Seat を外して取得接続を閉じます。一時画面は最後の利用が終わると消えます。

`api` 導入前のクライアントは `windows` と `wmc` を上記の JSON に更新してください。`revision`、`initial_position`、`kind` などの内部状態は返しません。
