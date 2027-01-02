# 症状別トラブルシューティング

[目次](../index.md) · [不具合報告と診断ログ](report.md)

[突然終了](#突然終了した) · [ログインと設定](#ログインと設定) · [画面と GPU](#画面と-gpu) · [DMS](#dms) · [アプリと入力](#アプリと入力) · [日本語入力](#日本語入力) · [画面共有](#画面共有と撮影) · [RD](#リモートデスクトップ) · [MCP](#mcp)

## 突然終了した

### ログイン画面に戻った

再ログイン後に `axial report` を実行します。起動できなければ同じユーザーで TTY から実行できます。[該当するセッション](report.md#発生時の記録を探す)で次の行を探します。

- `[panic]` があれば、失敗したスレッド、理由、バックトレースを確認します。
- `startup client exited` は `axial -- コマンド` で指定したアプリの異常終了です。この起動方法ではアプリが正常終了してもセッションが閉じます。`shell` に登録したパネルが終了した場合は Axial が動き続けます。
- `GPU completion timed out` は描画完了、`KMS page flip timed out` は画面の切り替えを 5 秒以内に確認できず、バッファの再利用を避けて終了したことを示します。**この記録だけではドライバーが原因か分かりません。**

### 終了したのにログがない

`No saved Axial diagnostics.` は Axial が読める記録がないという意味です。**正常終了したかどうかは判定できません。** 強制終了や GPU 停止では記録が残らない場合があります。

```sh
coredumpctl list
journalctl -k -b -g 'Xid|GPU|oom-kill'
```

再起動を挟んだ場合は `-b` を `-b -1` に替えます。`report` 自体が見つからない場合は `axial --version` と `axial --help` で、端末から呼び出している実行ファイルの版と利用できるコマンドを確認します。更新前のセッションの記録は後から作れません。

### Minecraft のプレイ中に落ちた

**報告された終了の原因は不明です。** ゲームだけが閉じた場合は、次の起動前に該当プロファイルの `logs/latest.log` と `crash-reports/` を確認します。ログイン画面まで戻った場合は、同じ時間帯の Java、Axial、GPU の記録を照合します。[日本語入力の問題](#minecraft-java-edition-で日本語が入力できない)との関連は確認できていません。

## ログインと設定

### ログイン直後に背景しか出ない

既定の **Super + /** で WMC が開けば、Axial は入力を受けています。パネルは別途 [DMS などのシェル](../configuration/programs.md#セッションとシェル)を設定して再ログインします。

### 開いたはずの窓が見つからない

**Mod + M** → アプリ名の一部 → **Tab** → **Enter** で窓の場所に移動します。窓を今の画面に呼び寄せる場合は最初に **Mod + C** を使います。同名の窓は [WMC](../controls/wmc.md#検索と確定) で `title:` や `pid:` によって絞り込めます。

### 端末を変更しても Super + Enter が効かない

既定の **Super + Enter** は Alacritty を起動します。[Applications](../configuration/programs.md#アプリと起動キー) の **Launch and media keys** で変更します。**Terminal** の既定キーは **Home + Enter** です。

### Configuration failed としか出ない

設定ファイルやシェーダーの原文がエラーに含まれるため、詳細は端末で確認します。別ファイルで起動した場合は検査にも `--config FILE` を付けます。

```sh
axial --check-config
axial wmc --check-config
```

上は `config.yaml`、下は `wmc.yaml` の検査です。成功しても GPU やモニターの動作は確認できません。

### 保存しても設定が変わらない

全 Seat でキーとボタンを離し、ジェスチャーを終えます。再読み込みに失敗すると直前の設定が残ります。**Applies when Axial restarts** の項目は再起動が必要です。[保存と試用](../configuration/settings.md#保存と試用)も確認してください。

### DMS でログアウトすると SDDM が戻らない

**次回の回避策**として、作業を保存して手元の **Ctrl + Alt + Esc** で終了します。RD クライアント内では最小化になります。`journalctl -b -u sddm` で `sddm-helper` の `SIGTERM` と終了コード 1 を確認します。再起動後は `-b -1` を使います。

## 画面と GPU

### GPU や端子を指定すると起動できない

`axial --list-gpus` で描画 GPU の `card`、`render`、`DMA-BUF` と、端子ごとの `preferred-resolution Hz` を確認します。

- `no compatible Vulkan 1.3 graphics device` が出る場合は Dynamic Rendering、Synchronization2、BGRA サンプリングが必要です。物理出力には DRM ノードと DMA-BUF の取り込みも必要です。
- `unknown or ambiguous connector` なら `card2-DP-1` のようにカード名を付けます。固定した端子や Hz が使えない場合は `config.yaml` の `gpu` を削除し、`outputs: []` に戻して再起動します。起動引数での指定も外してください。[GPU と起動時の出力](../configuration/displays.md#gpu-と起動時の出力)

### 画面配置を変えたら見えない、隣へポインターが移らない

**試用中は確定せず 15 秒待ちます。** 配置は角だけでなく辺を接続します。保存済みの配置を初期化するには、Axial 終了後に `${XDG_STATE_HOME:-$HOME/.local/state}/axial/outputs.json` を退避します。[配置と回転](../configuration/displays.md#配置と回転)

**YAML の直接編集、起動時の GPU・Hz 指定には自動復元がありません。** `wlr-randr` での解像度・Hz・倍率の変更や出力の無効化には対応していません。

### 内蔵画面と外部モニターの片方しか映らない

まず端子を自動選択に戻し、各画面が単独で映るか確認します。指定 Hz が再接続後に使えない場合、その端子は停止したままです。**複数 GPU にまたがる同時出力、混在 Hz、再接続は実機検証が完了していません。** [描画と表示の経路](../development/outputs.md)を確認してください。

### 4K で左半分が右にも映る、下部に縞が出る

**原因は未特定です。両方を直せる設定は確認できていません。** NVIDIA 620.73.04 と 4K 2 台の環境では、30 Hz に下げると左右の複製だけが消え、縞は残りました。同じ端子で 30 Hz と 60 Hz を比較します。Hz だけでは DSC の使用有無は分かりません。

古い画面の断片が残る症状では、GBM で表示バッファを確保して改善した例があります。`axial report` の `KMS` と `GBM modifier=` を確認します。**キャプチャが正常でも、`--probe` が通っても、実際の表示が正常とは限りません。** [実画面の検査](../development/testing.md)

### 統計の FPS が 0 になる、GPU が「—」になる

静止中に合成がなければ 0 FPS で正常です。**「—」は未計測です。** GPU 時間が 0 という意味ではありません。`--stats` の表示も静止中は更新されません。別の画面の WMC から [`info stats viewport:`](../development/performance.md) で対象を選びます。

## DMS

### パネルはあるのに Mod + Space や Mod + V が効かない

端末で `dms ipc call launcher toggle` または `dms ipc call clipboard toggle` を実行します。これで開く場合は [DMS の設定例](../../../examples/dms.yaml) と `shortcuts.commands` を比べます。この項目はマップ全体を置き換えるため、残したい割り当ても一緒に書きます。

### 文字を選択・コピーした後、通知とトレイが止まる

**`EOF` だけでは切断理由は分かりません。** `axial report` で `limit=`、`objects=`、`wl_callback=` を探し、同じ接続の上限と個数を確認します。DMS の古い主選択の通知が蓄積する経路には対処済みですが、長時間の実機確認は終わっていません。

### モニターを外すとパネルが消える

切断直前に `invalid method 0 (since 1 < 3)` が出る問題は、出力管理 v3 への対応で修正しました。修正後は実機で抜き差ししても DMS が動き続けることを確認しています。旧版なら更新して再ログインします。

パネルの一時復旧には同じセッションで `dms run` を実行します。**ロックは解除できません。** 単独で起動した DMS には[登録済みシェルの管理権限](../configuration/programs.md#セッションとシェル)が自動では付きません。

### バーの透明な部分をクリックしても背後の窓に届かない

DMS のバー設定で **Scroll wheel → Scroll on empty strip** をオフにします。空白部分のスクロールも背後の窓に届くようになります。

## アプリと入力

### Electron などの窓が別の Seat に反応しない

`input is busy on another seat` が出たら、元の Seat のキーとボタンを離し、ドラッグを終えてから操作したい Seat でクリックします。単一 Seat のアプリでは同じ接続の窓も一緒に切り替わります。主 Seat にしか反応しない場合は [Single-seat compatibility](../configuration/programs.md#seat-が一つしか扱えないアプリ) に登録してアプリを起動し直します。

### 共有キーボードの入力先が変わらない

マウスの移動やスクロールでは切り替わりません。キーを離し、入力したい側のマウスでクリックするか **Mod + F6** を押して離します。[機器の共有](../configuration/input.md#機器の共有)

### グローバルショートカットが手元でしか動かない

**Shortcuts → Global shortcuts → Edit** で対象の Seat が **Allow on** に含まれるか確認します。RD では再接続で Seat 名が変わります。ロック中やアプリによるショートカット抑止中は発火しません。[アプリへの許可](../configuration/input.md#アプリへの許可)

<a id="gtk-clipboard"></a>
### Seat を替えても前の画像が貼られる

**Wayland 版 GTK 3.24.52 の同一プロセス内では未解決です。** アプリが新しい内容を要求しない場合、Axial から貼り付けを強制できません。Seat ごとに貼り付け先を別プロセスにすると、別々の内容を貼れることを確認しています。[クリップボード](../integrations/desktop.md#クリップボード)

### VS Code や Edge が別のデスクトップに開く

既存プロセスに起動要求が転送される場合があります。Axial 内で[一時プロファイル](../configuration/programs.md#別のデスクトップに開く場合)を使って比較します。別の Viewport を作ってもアプリのプロセスは分離されません。

### テーマを変えても一部の窓だけ元の色のままになる

既存の Qt 6 の窓と Wayland 版 GTK 3 で反映されない例があります。変更後に新しく開いた窓と比較してください。**TTY とログイン画面からの起動で同じ結果になるかは実機未確認です。**

## 日本語入力

### RD と MCP で入力モードが連動したり、しなかったりする

**断続的な連動の原因は未特定です。** Fcitx5 の `ShareInputState=No` を確認し、別プロセスの端末で片方だけ切り替え、両方に `a` を入力します。トレイの表示だけで判断せず、確定文字を比較します。MCP では `key` を使います。

XIM や Fcitx5 に直接接続するアプリが同じ入力欄の状態を共有している場合、Axial だけでは分離できません。[Seat ごとの IME 設定](../integrations/desktop.md#fcitx5-と-mozc)

### 手元では変換できるのに RD では入力できない

同じ接続で、物理画面のロック前・ロック中・解除後を比べます。**ロック中だけ入力できない問題は、解決を確認できていません。** 通常時も主 Seat だけで変換できる場合は、[単一 Seat の互換設定](../configuration/programs.md#seat-が一つしか扱えないアプリ)を試します。

### Minecraft Java Edition で日本語が入力できない

**ゲーム内で確実に変換できる方法は確認できていません。** 端末で [Fcitx5 と Mozc](../integrations/desktop.md#fcitx5-と-mozc) が使えたら、**Mod + /** → `info Minecraft` → **Tab** → **Enter** でゲームの窓を選び、**Protocol** を確認します。

- **Xwayland** で変換の **Enter** がチャットを送信する場合は、`nihon` → **Space** → **Ctrl + M** を試します。「日本」が入ったことを確認してから **Enter** で送信します。
- **Wayland** でローマ字のままなら `xwayland: true` を確認し、ランチャーを完全に終了して X11 で起動し直します。Modrinth なら `env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 XMODIFIERS=@im=fcitx modrinth-app` です。ゲーム側の **Protocol** を再確認します。

LWJGL 3.3.3 付属の GLFW 3.4.0 の試験では、Xwayland で確定文字が Enter より後に届き、Wayland では変換されませんでした。ゲームの版や Mod によって入力経路は変わります。

## 画面共有と撮影

### OBS が起動直後に終了する

OBS の `eglCreateWindowSurface failed` と同時に Axial の `renderer memory allocation limit exceeded` が出た旧版の問題は、DMA-BUF の取り込みを別枠にして修正しました。OBS 33.0.3 の起動を 4K ヘッドレス環境で確認しています。**EGL のエラーだけでは同じ原因と断定できません。** 現行版では `DMA-BUF import limit exceeded` と `renderer-owned memory limit exceeded` を区別します。

### OBS や Discord で共有する画面や窓を選べない

[ポータルの検査](../integrations/sharing.md#共有できないとき)で `AvailableSourceTypes` を確認します。`u 1` はモニターだけ、`u 3` は窓も対象です。Axial を直接起動するときは `--screencopy` が必要です。RD・MCP 用の `--capture` だけでは有効になりません。

### PrintScreen を押しても PNG が見つからない

`/usr/bin/grim` の有無と `Print`・`SysRq` への独自の割り当てを確認します。[撮影後の編集](../integrations/sharing.md#スクリーンショット)を有効にした場合はエディターで保存します。直接保存の場合は `GRIM_DEFAULT_DIR`、XDG の画像フォルダー、作業ディレクトリの順に確認します。

### grim は動くのに Flameshot で撮れない

Flameshot は Screenshot ポータルを使います。[必要なパッケージ](../integrations/sharing.md#スクリーンショット)を確認して再ログインし、`flameshot gui` を試します。Flameshot 15 の範囲選択は隔離環境で確認済みですが、**縦横 2 画面での選択位置は実機未確認です。**

### ロック後も映像が配信される

**物理画面のロックでは全配信を停止できません。** 独立した Viewport と個別の窓の配信は続きます。すべて止めるには配信やサーバーを先に停止します。物理画面の共有は解除後に選び直してください。[ロックの対象](../integrations/sharing.md#画面ロック)

## リモートデスクトップ

### 別の PC から接続できない、一覧は出るのに映らない

`127.0.0.1` で待ち受けている場合は同じ PC からしか接続できません。[ホストの待受 IP](../integrations/rd.md#ホストで有効にする)、UDP ポート（既定 4433）、両端の版を確認します。次のユーザー名、アドレス、画面名は接続先に合わせます。

```sh
axial-rd-client alice@192.168.1.10 --list
axial-rd-client alice@192.168.1.10 --probe --view-only --viewport DP-5-Viewport
```

`--list` の成功で確認できるのは認証と一覧の取得までです。`--probe` は最初のフレームの復号・色変換まで確認します。**実際の表示や入力は検査しません。**

**Windows で緑一色になる問題は、現行版での解消を確認できていません。** `D3D11 AV1` の出力と実画面を比較します。

### 閲覧できるのに操作用の接続が失敗する

`--view-only` は予備 Seat を使いません。`cannot claim seat` が出たら名前の重複と[予備枠](../configuration/input.md#予備枠)を確認します。不要な RD を切断するか、MCP の作業を `finish({})` で終了します。枠数の変更には再起動が必要です。

### ログインすると RD が切れる

[ログイン画面の RD](../integrations/greeter.md#認証画面を共有する) は認証後のデスクトップには引き継がれません。利用者の RD に接続し直します。ログイン画面では閲覧を含めて 1 接続だけです。

### Windows の半角／全角が初回に二重に切り替わり、以降は効かない

**原因は不明で、解決には至っていません。** 当面はシェルから手動で切り替えます。`--stats` で初回と次の押下を比較します。1 回押して離すごとに `keyboard_down` が 1、`keyboard` が 2 増えるのが目安です。[入力の診断](../integrations/rd.md#映像と入力の診断)

Enter 周辺の記号だけがずれる場合はクライアントの版と接続先の [XKB 配列](../configuration/input.md#キーボード)を確認します。

### Android で英字は打てても日本語を確定できない

**`text-input-v3` 非対応の入力欄には確定文字を直接送れません。** 対応する入力欄にフォーカスして試します。[Android の操作](../integrations/rd.md#android)

## MCP

### 共有した画面を操作できない

**`--share-current` と `--viewport` は閲覧専用です。** `--create 1280x720 --input` で作成した作業画面だけを操作できます。独立した画面でも World は共通です。[権限の選択](../integrations/mcp.md#権限を選ぶ)

### text が失敗する

`no enabled text-input-v3 at keyboard focus` なら対応する入力欄をクリックします。非対応の欄では `key` でキーを送ります。`input method is composing` なら変換を確定または取り消してから再試行します。

### stale observation_id が出る、しばらくすると作業画面が消える

作業画面で `observe` をやり直し、新しい ID を使います。無操作で期限切れ（既定 300 秒）になった場合は `start` で作業画面を作り直します。閉じた共有を再開するにはホストで `axial-mcp` を起動し直してください。[終了と再接続](../integrations/mcp.md#終了と再接続)
