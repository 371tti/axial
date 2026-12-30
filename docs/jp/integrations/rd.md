# リモートデスクトップを使う

[English](../../en/integrations/rd.md) · [目次](../index.md)

別の端末から同じ [World](../concepts/world.md) を操作します。新しい画面ではカメラと入力が独立します。既存の画面に接続すると、カメラの移動も相手に見えます。[物理画面のロック](sharing.md)中も独立した画面への接続は続きます。

| 端末 | 必要な AV1 機能 |
|---|---|
| Axial ホスト | Vulkan Video で符号化 |
| Linux / Windows クライアント | Linux は Vulkan Video、Windows は D3D11 Video で復号 |
| Android 10 以降（arm64-v8a / x86_64） | 指定解像度を MediaCodec で復号 |

[インストーラー](../getting-started/install.md)にはサーバーとクライアントが付属します。[単体版](https://github.com/371tti/axial/releases/latest)もホストと同じ版に揃えます。[ログイン前の接続](greeter.md)は別に設定します。

## ホストで有効にする

1. `axial-rd-server passwd alice` で RD 専用の名前とパスワードを登録します。アカウントは一つで、再登録すると置き換わります。認証情報とサーバー鍵は本人だけがアクセスできる `~/.config/axial/rd/` に保存されます。
2. 設定の **Remote access** でサーバーを有効にして待受 IP を指定するか、`~/.config/axial/config.yaml` に次を設定します。`capture` を有効に変更したら再ログインします。

```yaml
capture: true
rd_server: 192.168.1.10
```

IP はホストのアドレスに置き換えます。`127.0.0.1` は同じ PC、`0.0.0.0` は全 IPv4 インターフェイスです。既定の `rd_server: null` では自動起動しません。手動なら Axial 起動後に `axial-rd-server 192.168.1.10` を実行します。IP 省略時は `127.0.0.1` です。自動起動したサーバーは Axial と同時に終了します。

## PC から接続する

初回は両端の公開鍵 SHA-256 が一致することを確認し、`yes` と入力して RD パスワードを送ります。鍵が変わった場合は接続を止め、変更を別経路で確認した場合だけ同じ宛先に `--forget` を実行して再照合します。

```sh
axial-rd-client alice@192.168.1.10 --list
axial-rd-client alice@192.168.1.10 --viewport DP-5-Viewport --view-only
axial-rd-client alice@192.168.1.10 --size 1920x1080
```

Windows の PowerShell では `.\axial-rd-client.exe`、Linux 単体版では `chmod +x axial-rd-client-linux-x86_64` の後に `./axial-rd-client-linux-x86_64` を使います。

- `--list` で画面名を確認します。`--viewport` は既存画面の解像度を維持します。`--view-only` は入力せず予備 Seat を使いません。操作には空きが一つ必要です。
- 画面名を省略すると一時画面を作ります。既定はクライアントの主画面サイズで、奇数辺は 1 px 短くします。[AV1 の上限](../api/rd.md)を超える場合は `--size` で偶数寸法を指定します。
- **Ctrl + Alt + Esc** で接続を保って最小化します。選び直すと全画面に戻り、閉じると切断します。Windows は前面で Win、Alt + Tab、Alt + F4 を接続先に送りますが、Ctrl + Alt + Delete は手元で処理します。

## 画質と帯域

[`~/.config/axial/rd.yaml`](../../../rd.yaml) はサーバー起動時に読みます。既定は UDP 4433、映像の目標上限 5 Mbps、30 fps、最大 Q-index 200 です。ポートを変更したらクライアントに `--port` を指定します。映像設定は接続ごとに上書きできます。

```sh
axial-rd-client alice@192.168.1.10 --bitrate 100M --fps 60 --max-q-index 1 --stats
```

上は高速 LAN で画質を優先する例です。`--bitrate` は 500K〜500M bps、`--fps` は 1〜240、`--max-q-index` は 1〜220。1 で最高画質に固定し、大きくすると混雑時に強く圧縮できます。最高画質でも 8 bit・4:2:0 のため色文字がにじむ場合があります。送信待ちが増えると目標を下げ、空くと指定値まで戻します。動きが重ければ解像度を下げます。

## Android

1. **Axial RD → PC を追加** でホストと RD 名を入力します。詳細設定で UDP ポート、帯域、FPS を変更できます。「新しい画面」は既定 1280×720 で、端末の比率に合わせた縦横も選べます。「既存の画面」は名前を空にするとログイン後に選べます。
2. カードをタップし鍵を照合してパスワードを入力します。パスワードは保存しません。鍵の交換を確認したらカードの ⋮ → **サーバーの鍵を削除** で登録を外します。
3. 指 1 本で移動、タップで左クリック、長押ししてドラッグ。2 本指のタップで右クリック、スライドでスクロールします。ピンチは端末だけを拡大し、拡大中は 2 本指で表示範囲を動かします。
4. **Viewport** ではドラッグとピンチでカメラを動かします。照準ボタンで原点・等倍に戻します。**Window** では 1 本指で移動、2 本指の間隔で左上を固定してサイズ変更します。チェックを外すと通常操作に戻ります。
5. キーボードボタンから修飾キーや矢印も使えます。端末で変換した文字の確定には `text-input-v3` 対応欄が必要です。回転中は接続を維持し、電源ボタンまたはアプリの非表示で切断します。

## 映像と入力の診断

`--probe --size 1920x1080` はウィンドウを開かず制御の往復時間と最初のフレームの復号・色変換を確認します。成功したら `--probe` を `--stats` に替え、画面を数秒スクロールします。

- `UDP` は全受信ペイロード、`AV1` は組み立て済み映像、`incomplete` は一部だけ受信して新しいフレームに置き換わった件数です。静止中の映像は 0 でも正常です。`Qavg` は平均 Q-index、`RTT` は往復時間です。ホストは `rd.yaml` の `stats: true` で `target`、`lost`、`dropped`、`queue` を確認できます。
- 入力時の `acknowledged` は Seat の処理までの往復です。Windows の半角／全角ではポインターを動かして基準値を取り、1 回押して離し、1 秒後にまた動かします。`kanji` が `button` なら `keyboard_received` は +1〜2、`toggle` なら +1。どちらも `keyboard_down` は +1、`keyboard` は +2 が目安です。同じ接続で繰り返し、送信数が合えば [IME](desktop.md) を確認します。
