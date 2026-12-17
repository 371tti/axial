# Viewport と Seat

[English](../../en/guide/viewport.md) · [利用ガイド](../guide.md) · [設計仕様](../architecture.md)

Viewport は作業空間の表示範囲、Seat はキーボードやポインターなどの入力をまとめた単位です。複数の Seat で同じ Viewport を操作できます。入力先を割り当てずに Seat だけを確保することもできます。

起動時だけ Seat を検出する GUI 向けに、`preallocated_seats: 2` で予備の入力 Seat を2個公開できます。既定は1です。Viewport の数は制限しません。予約だけでは共有画面は増えません。

## Seat の割り当て

予備 Seat を使うには `$XDG_RUNTIME_DIR/axial-pool.sock` に接続し、最初に `claim alice` を改行付きで送ります。`OK reserved-1` などの応答後、未割り当ての状態になります。例えば同じ接続で `create work`、`attach work` を順に送ります。別の Seat からも `attach work` で同じ画面を操作できます。名前は接続中のみ有効です。満席時は接続を閉じ、切断時に Seat を返却します。予約有効時は CLI の `--agent` に `pool` と `reserved-` で始まる名前を使えません。

## Viewport の取得

既定の `capture: true` では、同一ユーザーの取得用ソケット `$XDG_RUNTIME_DIR/axial-views.sock` が開きます。`capture: false` で無効化できます。`--capture` と `--no-capture` は起動時に設定を上書きします。コマンドは改行で区切ります。

- `list` は `OK` に続けて Viewport 名を返します。
- `create work 1920x1080` は一時 Viewport を作成し、`open work` は既存のカメラと解像度を共有します。どちらも成功時は先頭の 1 バイト `F` とともに `SCM_RIGHTS` で Wayland 接続を渡し、続けて `ID wl_output名 幅x高さ` の行を返します。失敗時は `ERR` で始まる行を返します。
- 受け取った接続では選んだ画面だけが見えます。`ext-image-copy-capture-v1` で取得し、使い終わったら接続を閉じます。入力が必要な場合だけ別途 Seat を借りて `attach work` します。一時 Viewport は最後の閲覧・録画と Seat の利用が終わると消えます。Window は残ります。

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

## Computer Use

TTY を切り替えずに試す例です。Vulkan と本人所有・非公開の `XDG_RUNTIME_DIR` が必要です。

```bash
target/debug/axial --config ./config.yaml --headless 1280x720 --duration 120 --agent alice --agent bob -- \
  zenity --text-info --filename=docs/jp/guide.md --width=800 --height=500
```

同じ `XDG_RUNTIME_DIR` の別端末で、リポジトリ直下から [Python API](../../../tools/axial_agent.py) を使えます。Python 3.10 以降の標準ライブラリだけで動きます。例では固定 Seat で画像を保存し、次に予備 Seat を借りて同じ Viewport の中央をクリックし、下矢印とスクロールを送ります。

```python
from pathlib import Path
from tools.axial_agent import Seat

with Seat("alice") as seat:
    print(seat.info(), seat.windows())
    Path("frame.png").write_bytes(seat.capture().png())

with Seat.claim("robot") as seat:
    print(seat.viewports())
    seat.attach("alice")
    seat.click(640, 360)
    seat.press(108)  # Down
    seat.scroll(0, 1)
```

`capture("bob")` は入力先を変えずに別の画面を取得します。画像は `.bgra` で直接読めます。`press(29, 30)` は Ctrl+A を送り、逆順にキーを解放します。ドラッグには `with seat.hold(272, button=True):` の中で `seat.motion(dx, dy)` を使います。接続を閉じると借りた Seat が返却されます。

下表の要求は `seat.request("create", "work")` のように引数を分けて送れます。拒否された場合は `CommandError` が発生し、同じ接続で次の要求を送れます。

### ソケット仕様

- 予備 Seat は既定で 1 個です。`preallocated_seats: 0` で予備 Seat 用のソケットを無効にできます。既定の `seat0` ソケットは主画面の読み取り専用、`--agent NAME` は追加 Seat と同名の Viewport を作って初期割り当てします。主画面自体に入力する `--agent seat0` はヘッドレス専用で、画面取得も含みます。
- 各 Seat はウィンドウとアプリの状態を共有します。同じユーザーのプロセスがアクセスできるため、信頼できる環境でだけ有効にしてください。[入力に一つの Seat しか使わないアプリ](workarounds.md#electron-seat)は、操作したい Seat からウィンドウをクリックして切り替えます。
- `$XDG_RUNTIME_DIR/axial-NAME.sock` へ Unix ストリームで接続します。主画面名は `seat0`、追加名は英数字・`_`・`-` の 1〜32 文字です。1 Seat につき同時 1 接続です。切断時に押下状態を解放します。
- 1 行 1 要求、改行込み 256 バイト以内です。応答は `OK` に続く値または `ERR` と理由の 1 行です。`capture` の成功時だけ `BGRA8 幅 高さ フレームID` の行と、左上から順に詰めた `幅 × 高さ × 4` バイトが続きます。物理画面での表示完了を保証するものではありません。

| 要求 | 内容 |
|---|---|
| `list` | Viewport 名を空白区切りで取得 |
| `create NAME` | 主画面と同じ寸法の外部取得用 Viewport を作成。割り当ては変更しない |
| `destroy NAME` | 全 Seat を外した外部取得用 Viewport を削除。画面共有も停止する |
| `attach NAME` | 追加 Seat の入力先を選択。物理画面は `DP-5-Viewport` など |
| `detach` | 入力先を外し、Seat と Viewport は残す |
| `info` | 幅、高さ、ポインタ X Y、Viewport 左下の World 座標 X Y、一時的な倍率、フォーカス中のウィンドウ ID（なしは 0） |
| `windows` | ウィンドウごとの `ID,X,Y,幅,高さ` を空白区切りで返す。座標は画面基準、画面外も含む |
| `capture` / `capture NAME` | カーソルを含む合成画像を取得。追加 Seat では未割り当てでも名前を指定でき、入力先は変わらない。読み取り専用ソケットは主画面のみ |
| `view X Y` | 割り当て先の Viewport 左下を整数の World 座標で指定。中央のグリッド領域を最寄りの交点に揃える |
| `move X Y` | 画面内の絶対座標に移動 |
| `motion DX DY` | Seat に相対移動量を送信。右・下が正で小数も指定可能 |
| `button 272 down` / `button 272 up` | evdev マウスボタン。左は 272、右は 273 |
| `key 30 down` / `key 30 up` | evdev キー。30 は A |
| `scroll DX DY` | 水平・垂直のホイール刻み数。正は右・下 |
