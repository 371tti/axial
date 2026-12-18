# リモートデスクトップ

[English](../../en/guide/remote-desktop.md) · [利用ガイド](../guide.md) · [既知の問題と回避策](workarounds.md)

[RD](../remote-desktop.md) にはホスト側で Vulkan Video の AV1 ハードウェア符号化、クライアント側で AV1 ハードウェア復号が必要です。Linux クライアントは Vulkan Video、Windows クライアントは D3D11 Video を使います。Windows のビルドには Rust の MSVC ツールチェーン、Visual Studio の C++ ビルドツール、Windows SDK を用意してください。Slang は Windows クライアントには不要です。

[Releases](https://github.com/371tti/axial/releases) の Windows x64 版は `axial-rd-client.exe`、Linux x86_64 版は `axial-rd-client-linux-x86_64` です。Windows では PowerShell で `.\axial-rd-client.exe alice@192.168.1.10`、Linux では `chmod +x axial-rd-client-linux-x86_64` の後に `./axial-rd-client-linux-x86_64 alice@192.168.1.10` で接続します。

[ビルド済みパッケージ](../guide.md) にはサーバーとクライアントが含まれます。以下の例では `cargo run -p axial-rd-server --` を `axial-rd-server`、クライアントの `cargo run … --` を `axial-rd-client` に置き換えてください。

## ホストの設定

ホストで初回登録またはパスワード変更時に `cargo run -p axial-rd-server -- passwd alice` を実行します。登録済みなら再設定は不要です。自動起動するには `~/.config/axial/config.yaml` に次を設定し、Axial を再起動します。

```yaml
capture: true
rd_server: 192.168.1.10
```

ホストの待受 IP を指定します。`127.0.0.1` は同じ PC 内、`0.0.0.0` は全 IPv4 インターフェイスで待ち受けます。既定の `rd_server: null` では自動起動しません。手動で起動する場合だけ Axial の起動後に `cargo run -p axial-rd-server -- 192.168.1.10` を実行します。

`./run.sh` と `./install.sh` は本体とサーバーを一緒にビルドします。自動起動したサーバーは Axial と同時に終了します。

[画面ロック中](sharing.md#画面ロック)も独立した Viewport への接続は継続します。

## クライアントから接続

クライアントからサーバーのアドレスを指定します。初回は双方の SHA-256 が一致することを確認してから `yes` を入力します。

```sh
cargo run -p axial-rd-client -- alice@192.168.1.10 --list
cargo run -p axial-rd-client -- alice@192.168.1.10 --probe --size 1920x1080
cargo run -p axial-rd-client --release -- alice@192.168.1.10
cargo run -p axial-rd-client --release -- alice@192.168.1.10 --viewport DP-5-Viewport --view-only
```

新規接続では手元の主画面の解像度に合わせます。主画面の指定がない環境では最初の画面を使います。奇数の辺は 1 ピクセル切り下げます。解像度を指定する場合や画面が AV1 の上限を超える場合は `--size 1920x1080` などを付けてください。`--viewport` は共有先の解像度を維持します。`--probe` は画面を開かず、指定がなければ 1920×1080 で診断します。

**手元に戻るには Ctrl + Alt + Esc** を押します。接続を維持したまま最小化し、ウィンドウを選び直すと全画面に戻ります。切断するには最小化後にタスクバーなどからウィンドウを閉じます。

全画面の対話接続では、マウスやトラックパッドの相対移動量をリモートに送ります。Windows では前面にある間、左右の Windows キーをそれぞれ接続先の Super キーとして扱い、Alt + Tab や Alt + F4 も接続先に送ります。OS や WM が予約するキー、入力の専有を許可しない環境では一部の操作が手元に残ります。手元も Axial の場合は本体をあわせて更新してください。

Windows では `--stats` に `keyboard: foreground grab active (DirectInput buffered)` が出たら、最初に Win キーを長押ししてください。既定の設定では接続先にグリッドが表示され、離しても手元のスタートメニューは開きません。`Home + Enter` で接続先のターミナルが開くことも確認してください。接続先のキーに変換できない場合は手元の動作も抑止し、`--stats` に `unmapped key suppressed locally` と表示します。専有の開始に失敗した場合はエラーで終了します。`Ctrl + Alt + Delete` は Windows が処理します。

Windows 版は前面に戻るたびにキーの物理位置を自動取得します。接続先の[キーボード設定](settings.md#キーボードと日本語入力)は変更しません。日本語配列同士なら、接続先の端末で P の右から順に `@` と `[`、その下で `:` と `]` が入力できることを確認してください。Fcitx5 の切り替えキーが「半角／全角」なら、そのキーで日本語入力を切り替えます。

## 画質と帯域

6 Mbps 程度の回線を想定し、既定では映像を目標 5 Mbps、上限 30 fps に設定します。残りは通信ヘッダーや入力のための余裕です。動きの多い場面では圧縮を強め、それでも収まらない場合は更新頻度が下がります。4K でスクロールが重い場合は `--size 1920x1080` を試してください。

以前の `rd.yaml` に最高画質の設定が残っている場合も、次の指定で今回の接続だけ既定の帯域と画質にできます。

```sh
cargo run --release -p axial-rd-client -- alice@192.168.1.10 --bitrate 5M --fps 30 --max-q-index 200 --stats
```

高速な LAN で最高画質を優先する場合は次のように指定します。

```sh
cargo run --release -p axial-rd-client -- alice@192.168.1.10 --bitrate 100M --fps 60 --max-q-index 1 --stats
```

| クライアント指定 | 範囲と効果 |
|---|---|
| `--bitrate` | 500K〜500M bps。整数の bps、K、M を指定。送信待ちが増えると目標値を下げ、解消後は接続したまま指定値まで戻します。 |
| `--fps` | 1〜240。更新頻度の上限。同じ帯域なら下げると 1 枚に使えるデータ量が増えます。 |
| `--max-q-index` | 1〜220。1 で最高画質に固定します。大きいほど帯域不足時に強く圧縮できます。 |

AV1 は直近のキーフレームから差分を圧縮します。最高画質でも 8 bit・4:2:0 のため、細い色文字にはにじみが残る場合があります。

指定は今回の接続だけに適用します。省略した項目はサーバーの `rd.yaml` から引き継ぎます。接続時の `target ceiling` は映像の目標値の上限です。回線の空き帯域を測った値ではありません。

### 指定した帯域に届かない場合

`--bitrate 80M --stats` などで接続し、同じ画面を数秒間スクロールします。約 1 秒ごとに次の値が表示されます。

- `UDP` はこの接続で受信した UDP ペイロード全体、`AV1` と fps はその区間に組み立てが完了した映像です。フレームが区間をまたぐため、数秒分を比較してください。
- `incomplete` は一部を受け取った後、断片が揃う前に新しいフレームに置き換えられた件数です。全断片が届かなかったフレームは含みません。UDP が大きく AV1 が小さいときに件数が多ければ、断片の欠損や遅着が疑われます。
- `Qavg` は完成したフレームの平均 Q-index です。大きいほど圧縮が強く、完成した映像がなければ `-` です。`RTT` は QUIC の平滑化された往復時間です。
- `SCT=有効数/完成数` と `IntraBC=有効数` はフレームヘッダーで各機能が許可された枚数です。個々のブロックで使われた回数は示しません。新しいヘッダーを使うため、サーバーとクライアントを両方更新してください。
- 静止中は映像が 0 でも正常です。連続更新中に UDP も低い場合は、サーバーの [統計](#サーバーの既定値) と [模擬回線での比較](../rd-performance.md) を参照してください。

## 接続と切断

`--probe` は制御の往復時間を表示し、最初のフレームを GPU で復号・色変換して切断します。通常接続ではウィンドウを閉じると切断します。既定では独立した一時 Viewport を作り、`--viewport` で既存のカメラを共有します。`--view-only` を付けると Seat を消費しません。手動起動で待受 IP を省略すると 127.0.0.1 を使用します。既定は UDP 4433 です。`~/.config/axial/rd.yaml` の `port` を変更した場合はクライアントにも `--port` を指定してください。サーバーの鍵を交換したときだけ、交換を確認したうえで同じ接続先に `--forget` を指定し、次回の接続で照合し直します。

## 映像と入力の診断

映像が出ない場合は、同じ解像度で `--probe` を実行し、ウィンドウを開かずに復号できるか確認します。画像は保存しません。成功したら `--probe` を `--stats` に替えて実際の表示を確認します。`video GPU` に使用中の GPU が出ます。

- Windows の `probe: D3D11 AV1` は画面中央の最大 64×64 ピクセルで、復号後の YUV と変換後の RGB の値域を示します。YUV がすべて 0 なら診断は失敗します。
- Linux の `probe: decode status` は画面全体から 64×64 点を抜き取り、YUV と RGB の値域を示します。ドライバーが復号ステータスの取得に対応しない場合は `unsupported` と表示します。

入力が遅い場合は対話接続に `--stats` を追加します。例として `cargo run -p axial-rd-client --release -- alice@192.168.1.10 --stats` で接続し、ポインタを数秒動かします。入力中は約 1 秒ごとに端末に `input 番号 queued=待ち件数 total=累積入力数 keyboard=送信数 keyboard_received=受信数 keyboard_down=押下数` と同じ番号の `acknowledged` が出ます。`keyboard` は送信キューに入ったキーの押下と解放の合計です。`keyboard_received` はキー変換前にクライアントが受け取ったイベント数です。キーの内容は記録しません。`acknowledged` はサーバーが Seat への入力処理を終えるまでの往復時間です。アプリの応答や画面更新までの時間は含みません。

半角／全角の切り分けでは、ポインタを動かして基準値を確認し、対象キーだけを 1 回押して離します。1 秒後に再びポインタを動かし、各カウンターの増分を比べます。Windows の専有開始ログにある `kanji` は、DirectInput が報告した半角／全角キーの種類です。

専用キーの 1 回の操作で `keyboard_down`（送信した押下数）が 1、`keyboard` が 2 増えれば、押下と解放を 1 件ずつ送っています。初回だけでなく、同じ接続で数回確認します。

| `kanji` | `keyboard_received` の増分 | `keyboard_down` | `keyboard` |
|---|---:|---:|---:|
| `button`（通常） | +1 または +2 | +1 | +2 |
| `toggle`（状態変化のみ） | +1 | +1 | +2 |
| `absent`（専用キーなし） | 物理キーの割り当てによる | 同左 | 同左 |

受信数が変わらなければ手元の入力取得、受信数だけ増えればキー変換、両方増えれば送信したキーの対応と接続先の IME・アプリを確認します。

## サーバーの既定値

`rd.yaml` には次の値を指定できます。省略時はこの例の値になります。`stats: true` にすると映像送信中に FPS、現在の目標値 `target`、実際の UDP 送信量 `UDP`、直近のパケット損失数 `lost`、累積送信見送り数 `dropped`、送信前の待ち量 `queue`、往復時間、累積 CPU 時間を出力します。静止画面やカーソルだけの更新では、通信量が目標値を大きく下回ることがあります。

```yaml
port: 4433
fps: 30
bitrate: 5000000
max_q_index: 200
stats: false
```
