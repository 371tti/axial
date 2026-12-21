# Viewport と Seat

[English](../../en/guide/viewport.md) · [利用ガイド](../guide.md)

[MCP の使い方](#axial-mcp) · [操作 GUI](#viewport-操作-gui) · [Seat の割り当て](#seat-の割り当て) · [画面取得](#viewport-の取得) · [制御ソケット](#ソケット仕様)

**Viewport** はデスクトップのどこを見るかを決めるカメラです。**Seat** はキーボードやポインターなどの入力をまとめた単位です。同じ Viewport を複数の Seat で操作できます。入力先を決めずに Seat だけを確保することもできます。

![Mod を押して見える Design と Editor の枠と、Iris と Atlas のカーソル](../../assets/screenshots/mcp-cursors.png)

**Mod** を押すと、ほかの Viewport の枠が表示されます。図では、左の **Design** を **Iris** が、右の **Editor** を **Atlas** が操作しています。画面の名前は枠に、操作している Seat の名前はカーソルに付きます。手元の標準カーソルは白い縁の付いた黒い矢印です。同じ画面を複数の Seat で操作するときは、手元のカーソルにも名前が付きます。

ロボットのアイコンは MCP が作った画面です。物理画面はモニター、RD は矢印付きモニター、その他の仮想画面は重なった四角で表示します。既存画面を共有してもアイコンは変わりません。

起動時だけ Seat を検出する GUI 向けに、`preallocated_seats: 2` で予備の入力 Seat を 2 個公開できます。既定は 1 個です。Viewport の数は制限しません。予約だけでは共有画面は増えません。

## axial-mcp

一時 Viewport も同じデスクトップを映します。**`--input` を許可すると、AI は既存のウィンドウも操作できます。** 画面を見せるだけなら読み取り専用の共有を選びます。

[2 つの MCP 接続を使ったデモ（12秒）](../../assets/axial-mcp.mp4)では、Iris が設定画面でアニメーションの長さを変更し、Atlas が端末で `config.yaml` を読み直します。それぞれの接続が別の Seat と Viewport を使います。

| 目的 | `axial-mcp` の引数 | 最初の操作 |
|---|---|---|
| 手元の画面を見せる | `--share-current` | `observe` で最初に共有した画面に固定 |
| 画面名を選んで見せる | `--viewport DP-5-Viewport` | `observe` |
| AI に専用のカメラと入力を渡す | `--create 1280x720 --input` | `start` で画面と Seat に名前を付ける |

`capture: true` と `mcp: true` が必要です（いずれも既定）。[設定画面の Remote access](settings.md#リモートアクセス) で MCP をオフにすると、MCP が使用中の画面と Seat を解放します。オンに戻したら操作用には `start` をやり直します。共有済みの画面を再び見せるには `axial-mcp` を起動し直します。

### ホストに登録する

どちらのインストーラーでも `/usr/bin/axial-mcp` が入ります。ChatGPT Desktop と Codex の共有設定への登録を許可すると、下の例と同じ引数で登録されます。自動登録には対話端末、`jq`、Codex CLI（ChatGPT 同梱版も可）が必要です。

手動で登録する場合は、Axial と同じユーザーで動く MCP ホストに次の設定を追加します。ホストが必要なときにプロセスを起動し、標準入出力で通信します。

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

登録後、Axial にログインした状態でホストの MCP サーバーを再起動します。`missing XDG_RUNTIME_DIR` と表示されたら、Axial 内の端末で `printenv XDG_RUNTIME_DIR` を実行し、その値をホストのサーバー環境変数に設定してください。インストーラーを再実行すると、手動変更していない自動登録のパスを更新できます。

### 操作用の画面を使う

- `--create` と併用する `--input` を付けると予備 Seat を一つ使います。RD と MCP から同時に操作するなら `preallocated_seats: 2` 以上に設定します。
- 上の設定では `start` に `{"viewport":"docs-review","seat":"Editor"}` を渡して作業画面を作ります。入力を許可しない場合は `seat` を省きます。推奨は 1280×720 です。必要なら作成時に `"size":[1921,1081]` のように指定できます。長辺 3840、短辺 2160 ピクセルまでで、縦画面にも対応します。
- `--input` では `viewports` で各画面の名前、解像度、位置、倍率、表示範囲が分かります。`work` が操作中の画面です。一覧の名前から他の画面を開くことはできません。
- `windows` で ID を調べ、`wmc` の `move #12` で対象を表示します。目で探すなら画面の解像度と見たい範囲に合わせて `viewport` で倍率を調整します。[ズームの操作例](../axial-mcp.md#ズームで目的の場所を探す)も参照してください。
- 操作前に `observe` で画面を取得します。`act` には拡縮後の画像の左上を基準とするピクセル座標を渡します。操作ごとに `wait` または `observe` で結果と次の観察 ID を取得します。
- 作業画面に加えて手元も見せるには引数に `--share-current` を加え、`observe` に `{"source":"shared"}` を渡します。`wait` は同じ画面を待ちます。共有画像の ID では操作できません。`observe({})` で作業画面を見直してから操作します。
- `act` の `actions` には、対応する入力欄に確定する `{"op":"text","text":"日本語 🙂"}` や、時間をかけて移動する `{"op":"move","x":400,"y":300,"duration_ms":250}` も指定できます。
- 外部送信や削除は実行前に確認してください。対象消失や物理画面のロックで接続が切れた場合は、利用可能になってからホストでサーバーを再起動します。

---

以降は開発者向けです。Python ツールはリポジトリのルートで実行します。自動操作には[テスト API](testing.md#ケースを追加する)も使えます。

## Viewport 操作 GUI

GTK 4.8 以降と Python の PyGObject が必要です。`preallocated_seats: 2` で Axial を起動し、Axial 内の端末から実行します。

```bash
python3 tools/viewport.py --claim alice
python3 tools/viewport.py --claim bob
```

1. 名前欄に `work` を入力して **Create** で生成します。**List** で既存名を確認し、**Select** で入力先を変えずにプレビューできます。
2. **Attach** で入力先にします。画像をクリックしてキーボードを使います。**Set camera** で操作先の Viewport の左下を World 座標で指定できます。
3. もう一つの端末から別名で起動し、同じ `work` に **Attach** すると複数 Seat を試せます。終了時は各 Seat を **Detach** し、不要な画面を **Destroy** します。

固定 Seat を使う場合は `--agent alice` で起動した環境で `python3 tools/viewport.py --socket axial-alice.sock` を実行します。プレビューは確認用で、約 150 ms ごとに最新画像を要求します。

## Seat の割り当て

予備 Seat を使うには `$XDG_RUNTIME_DIR/axial-pool.sock` に接続し、最初に `claim alice` を改行付きで送ります。`OK reserved-1` などの応答後、未割り当ての状態になります。例えば同じ接続で `create work`、`attach work` を順に送ります。別の Seat からも `attach work` で同じ画面を操作できます。名前は接続中のみ有効です。満席時は接続を閉じ、切断時に Seat を返却します。予約有効時は CLI の `--agent` に `pool` と `reserved-` で始まる名前を使えません。

## Viewport の取得

既定の `capture: true` では、同一ユーザーの取得用ソケット `$XDG_RUNTIME_DIR/axial-views.sock` が開きます。`capture: false` で無効化できます。`--capture` と `--no-capture` は起動時に設定を上書きします。コマンドは改行で区切ります。

- `list` は `OK` に続けて Viewport 名を返します。
- `create work 1920x1080` は一時 Viewport を作成します。末尾に `mcp` または `rd` を付けると作成元のアイコンを指定できます。入力や取得の権限には影響しません。`open work` は既存のカメラと解像度を共有します。`current` は手元の Seat で操作中の Viewport を開きます。成功時は先頭の 1 バイト `F` とともに `SCM_RIGHTS` で Wayland 接続を渡し、続けて `ID wl_output名 幅x高さ GENERATION NAME` の行を返します。失敗時は `ERR` で始まる行を返します。
- 受け取った接続では選んだ画面だけが見えます。`ext-image-copy-capture-v1` で取得し、使い終わったら接続を閉じます。入力する場合は別途 Seat を借り、`target ID GENERATION attach work` を送ります。以降も各入力の先頭に `target ID GENERATION` を付けると、取得元が変わった時点で Core が拒否します。一時 Viewport は最後の閲覧・録画と Seat の利用が終わると消えます。Window は残ります。

## ソケット仕様

- 予備 Seat は既定で 1 個です。`preallocated_seats: 0` で予備 Seat 用のソケットを無効にできます。既定の `seat0` ソケットは主画面の読み取り専用、`--agent NAME` は追加 Seat と同名の Viewport を作って初期割り当てします。主画面自体に入力する `--agent seat0` はヘッドレス専用で、画面取得も含みます。
- 各 Seat はウィンドウとアプリの状態を共有します。同じユーザーのプロセスがアクセスできるため、信頼できる環境でだけ有効にしてください。[入力に一つの Seat しか使わないアプリ](workarounds.md#electron-seat)は、操作したい Seat からウィンドウをクリックして切り替えます。
- `$XDG_RUNTIME_DIR/axial-NAME.sock` へ Unix ストリームで接続します。主画面名は `seat0`、追加名は英数字・`_`・`-` の 1〜32 文字です。1 Seat につき同時 1 接続です。切断時に押下状態を解放します。
- 1 行 1 要求、改行込み 24128 バイト以内です。応答は `OK` に続く値または `ERR` と理由の 1 行です。`capture` の成功時だけ `BGRA8 幅 高さ フレームID` の行と、左上から順に詰めた `幅 × 高さ × 4` バイトが続きます。物理画面での表示完了を保証するものではありません。

| 要求 | 内容 |
|---|---|
| `list` | Viewport 名を空白区切りで取得 |
| `windows` / `viewports` | 追加 Seat から Window 一覧と配置情報、または Viewport 一覧を JSON で取得 |
| `wmc COMMAND` | 追加 Seat で [WMC](controls.md#wmc) を実行し、結果を JSON で取得。セッション操作には手元のパネルを使う |
| `target ID GENERATION viewports` | 操作先を照合し、ロック中の物理画面を除く Viewport の情報を JSON 配列で返す |
| `create NAME` | 主画面と同じ寸法の外部取得用 Viewport を作成。割り当ては変更しない |
| `destroy NAME` | 全 Seat を外した外部取得用 Viewport を削除。画面共有も停止する |
| `attach NAME` | 追加 Seat の入力先を選択。物理画面は `DP-5-Viewport` など |
| `detach` | 入力先を外し、Seat と Viewport は残す |
| `info` | 幅、高さ、ポインタ X Y、Viewport 左下の World 座標 X Y、一時的な倍率、フォーカス中のウィンドウ ID（なしは 0） |
| `capture` / `capture NAME` | カーソルを含む合成画像を取得。追加 Seat では未割り当てでも名前を指定でき、入力先は変わらない。読み取り専用ソケットは主画面のみ |
| `view X Y` | 追加 Seat で割り当て先の Viewport 左下を整数の World 座標で指定。中央のグリッド領域を最寄りの交点に揃える |
| `pan DX DY` | 追加 Seat のカメラを World 座標の差分だけ移動。右・上が正 |
| `zoom SCALE` | 追加 Seat のカメラ倍率を指定。`1` で等倍に戻す |
| `move X Y` | 画面内の絶対座標に移動 |
| `motion DX DY` | Seat に相対移動量を送信。右・下が正で小数も指定可能 |
| `button 272 down` / `button 272 up` | evdev マウスボタン。左は 272、右は 273 |
| `key 30 down` / `key 30 up` | evdev キー。30 は A |
| `scroll DX DY` | 水平・垂直のホイール刻み数。正は右・下 |
| `target ID GENERATION text JSON_STRING` | 対象と世代を照合し、有効な text-input-v3 の入力欄に確定。NUL を含まない UTF-8 で 1〜4000 バイト |
