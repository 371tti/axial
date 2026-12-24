# Viewport と Seat

[English](../../en/guide/viewport.md) · [利用ガイド](../guide.md)

[MCP の使い方](#axial-mcp) · [操作 GUI](#viewport-操作-gui) · [Seat の割り当て](#seat-の割り当て) · [画面取得](#viewport-の取得) · [制御ソケット](../api/control.md)

**Viewport** はデスクトップのどこを見るかを決めるカメラです。**Seat** はキーボードやポインターなどの入力をまとめた単位です。同じ Viewport を複数の Seat で操作できます。入力先を決めずに Seat だけを確保することもできます。

![Mod を押して見える Design と Editor の枠と、Iris と Atlas のカーソル](../../assets/screenshots/mcp-cursors.png)

**Mod** を押すと、ほかの Viewport の枠が表示されます。図では、左の **Design** を **Iris** が、右の **Editor** を **Atlas** が操作しています。画面の名前は枠に、操作している Seat の名前はカーソルに付きます。手元の標準カーソルは白い縁の付いた黒い矢印です。同じ画面を複数の Seat で操作するときは、手元のカーソルにも名前が付きます。

ロボットのアイコンは MCP が作った画面です。物理画面はモニター、RD は矢印付きモニター、その他の仮想画面は重なった四角で表示します。既存画面を共有してもアイコンは変わりません。

[物理キーボードやマウスを分ける](settings.md#物理入力の-seat)と、同じ画面で別々のカーソルを使えます。起動時に設定済みの物理 Seat は予備数に含みません。起動後に増やした分は RD・MCP と同じ予備枠を使います。

起動時にしか Seat を検出しないアプリのため、既定で 16 枠の予備 Seat を公開します。[予備枠の数](settings.md#予備-seat-の数)を変更すると、次回の起動時に反映されます。予備枠は Viewport を作成せず、その数も制限しません。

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

### MCP の起動設定

移動時間とタイムアウトの既定値は [Remote access](settings.md#リモートアクセス) で変更できます。ホストごとに上書きするには登録設定で `args` を変更し、そのホストの `axial-mcp` を再起動します。Axial 本体の再起動は不要です。例えば移動を 200 ms、接続の自動解放を 10 分にする場合は、上の `args` を次の配列に置き換えます。

```json
["--create", "1280x720", "--input", "--cursor-duration", "200", "--idle-timeout", "600"]
```

| 引数 | 設定内容 | 省略時 |
|---|---|---|
| `--create 幅x高さ` | 作業画面の初期サイズ。推奨は `1280x720`。長辺 3840、短辺 2160 px まで | 作業画面なし |
| `--input` | 作業画面に予備 Seat を 1 個割り当てて操作を許可。`--create` が必要 | 閲覧のみ |
| `--cursor-duration ミリ秒` | `move` の所要時間。0〜1000 の整数。`--input` が必要 | `mcp_defaults.cursor_duration_ms`（既定 0） |
| `--viewport 名前` | 指定した既存画面を閲覧専用で共有 | 名前指定なし |
| `--share-current` | 初回の共有時に手元の主 Seat が見ている画面を固定 | 自動選択なし |
| `--idle-timeout 秒` | ツール呼び出しの間に Seat と画面取得の接続を保持する時間。1 以上の整数 | `mcp_defaults.idle_timeout_secs`（既定 300） |
| `--config パス` | `mcp_defaults` を読み込む Axial 設定ファイル | `$XDG_CONFIG_HOME/axial/config.yaml`（通常は `~/.config/axial/config.yaml`） |

作業画面か共有画面を少なくとも一つ指定します。`--viewport` と `--share-current` はどちらか一方だけ使えます。どちらも `--create` と併用できます。

作成時は `start` の `size` でその画面のサイズを、移動時は `move` の `duration_ms` でその 1 回の所要時間を上書きできます。`"duration_ms":0` は常に即時移動です。クリック、ドラッグ、スクロールには適用しません。

### 操作用の画面を使う

- RD と MCP から同時に操作するには、空きの予備 Seat が 2 枠必要です。
- `start` に `{"viewport":"docs-review","seat":"Editor"}` を渡して作業画面を作ります。入力を許可しない場合は `seat` を省きます。縦画面にする場合は、例えば `"size":[720,1280]` を追加します。
- `--input` では `viewports` で各画面の名前、解像度、位置、倍率、表示範囲が分かります。`work` が操作中の画面です。一覧の名前から他の画面を開くことはできません。
- `windows` で ID を調べ、`wmc` の `move #12` で対象を表示します。目で探すなら画面の解像度と見たい範囲に合わせて `viewport` で倍率を調整します。[ズームの操作例](../axial-mcp.md#ズームで目的の場所を探す)も参照してください。
- 操作前に `observe` で画面を取得します。`act` には拡縮後の画像の左上を基準とするピクセル座標を渡します。操作ごとに `wait` または `observe` で結果と次の観察 ID を取得します。
- 作業画面に加えて手元も見せるには引数に `--share-current` を加え、`observe` に `{"source":"shared"}` を渡します。`wait` は同じ画面を待ちます。共有画像の ID では操作できません。`observe({})` で作業画面を見直してから操作します。
- `act` の `actions` には、対応する入力欄に確定する `{"op":"text","text":"日本語 🙂"}` や、時間をかけて移動する `{"op":"move","x":400,"y":300,"duration_ms":250}` も指定できます。
- 外部送信や削除は実行前に確認してください。対象消失や物理画面のロックで接続が切れた場合は、利用可能になってからホストでサーバーを再起動します。

作業が終わったら `finish({})` を呼んで Seat と画面取得の接続を解放します。操作が途切れた場合も `--idle-timeout` の経過後に解放します。作業画面は `start` で作り直せます。一度閉じた共有画面を再び見せるときは、ホストから `axial-mcp` を再起動してください。

MCP の終了処理はアプリを閉じません。[一時画面の終了時に X11 アプリが落ちる場合の対処](workarounds.md#xwayland-output)も参照してください。

---

以降は開発者向けです。Python ツールはリポジトリのルートで実行します。自動操作には[テスト API](testing.md#ケースを追加する)も使えます。

## Viewport 操作 GUI

GTK 4.8 以降と Python の PyGObject が必要です。予備 Seat が 2 枠以上空いている状態で、Axial 内の端末から実行します。

```bash
python3 tools/viewport.py --claim alice
python3 tools/viewport.py --claim bob
```

1. 名前欄に `work` を入力して **Create** で生成します。**List** で既存名を確認し、**Select** で入力先を変えずにプレビューできます。
2. **Attach** で入力先にします。画像をクリックしてキーボードを使います。**Set camera** で操作先の Viewport の左下を World 座標で指定できます。
3. もう一つの端末から別名で起動し、同じ `work` に **Attach** すると複数 Seat を試せます。終了時は各 Seat を **Detach** し、不要な画面を **Destroy** します。

固定 Seat を使う場合は `--agent alice` で起動した環境で `python3 tools/viewport.py --socket axial-alice.sock` を実行します。プレビューは確認用で、約 150 ms ごとに最新画像を要求します。

## Seat の割り当て

`axial-pool.sock` で `claim alice` を送り、同じ接続で `create work`、`attach work` と順に送ります。共有する場合は別の Seat からも `attach work` を送ります。最後に接続を閉じると Seat が返却されます。固定 Seat には `--agent NAME` を使います。プール有効時の `pool` と `reserved-` で始まる名前は予約済みです。

## Viewport の取得

1 枚の画像には `capture`、継続的な取得には [Wayland 接続を受け取る方法](../api/control.md#experimental)を使います。`capture: true`（既定）で手元の読み取り専用ソケットと取得用ソケットが開きます。`--capture` と `--no-capture` で起動時に上書きできます。

## ソケット仕様

[Control API v1](../api/control.md) に接続例、権限、全要求とデータ形式をまとめています。[入力に一つの Seat しか使わないアプリ](workarounds.md#electron-seat)では、操作したい Seat から Window をクリックして切り替えます。
