# 症状別トラブルシューティング

[目次](../index.md)

最初に、同じ操作がどこまで届いたかを確認します。起動は設定 → GPU → 物理出力、入力は Seat → アプリ → IME、RD は認証 → 映像 → 入力の順です。

```sh
axial --version
axial --check-config
axial --list-gpus
journalctl --user -b -g 'axial|Xwayland|portal'
```

## 突然終了した

ログイン画面に戻ったら、再ログイン後に `axial report` を実行します。`[panic]` は Rust の panic とバックトレース、`[session-error]` はセッションの失敗理由です。正常終了しても前の記録は残るため、発生時刻と照合してください。末尾が `Z` の時刻は UTC です。

強制終了や GPU の停止では記録が残らない場合があります。`coredumpctl list` と `journalctl -k -b -g 'Xid|GPU|oom-kill'` を確認します。再起動を挟んだ場合は `-b -1` で前回の起動を調べます。

ゲームだけが閉じた場合は、ゲーム側のログを確認します。Minecraft Java Edition では、プレイしたプロファイルの `logs/latest.log` と `crash-reports/` を次の起動前に確認してください。

## Issue に診断ログを添付する

```sh
axial report
axial report -o axial-report.txt
```

最初のコマンドで内容を確認します。次のコマンドは本人だけが読めるファイルを新規作成します。Axial が起動しないときは同じユーザーで TTY から実行できます。自動送信はありません。

ログには OS・カーネル・CPU・メモリ、GPU とドライバー、起動時の画面モードや設定、直近のイベントが入ります。異常終了時にはメモリ使用量やスレッド数なども記録します。同じ内容は参照先を示し、採取時の環境は `[Current environment]` で区別します。

**添付前にファイルを開き、パスやエラー文、バックトレースに個人情報や秘密情報が残っていないか確認してください。** ホームのパスは `$HOME` に置き換わります。子アプリの出力も混ざる SDDM のログ全体は公開しないでください。

保存先は `${XDG_STATE_HOME:-$HOME/.local/state}/axial/` です。物理画面では今回と前回のセッション、ヘッドレスでは直近のセッションを残します。それぞれ最新の panic とセッションエラーを別に保持します。

## ログイン・表示

| 症状 | 確認と対処 |
|---|---|
| 背景だけで何も出ない | **Super + /** でパレットが開けば本体は動作しています。**Super + Enter** には Alacritty が必要です。[シェルの起動](../configuration/programs.md) |
| 画面配置を変えたら見えない | 設定画面での試用中なら、確定せずに 15 秒待つと元に戻ります。[出力名と反映時期](../configuration/displays.md) |
| 4K で左右が同じ、帯状に崩れる | 同じ端子で 30 Hz と 60 Hz を比較し、起動ログの `GBM scanout` と実画面を確認します。キャプチャと実画面では表示経路が異なります。[実機検査](../development/testing.md) |
| ログアウト後に SDDM が戻らない | 次回は作業を保存し、手元の **Ctrl + Alt + Esc** で終了します。`journalctl -b -1 -u sddm` で前回の `sddm-helper` の SIGTERM を確認します。 |
| モニターを外すと DMS が落ちる | Axial の更新後に再ログインします。同じセッションで `dms run` を実行するとパネルを再起動できます。ロック解除には使えません。 |

## アプリと入力

- **クリックが通らない**　DMS の Island 間だけならバーの **Scroll on empty strip** をオフにします。空白部分のスクロールも背後に届きます。
- **Electron が別の Seat に反応しない**　全キーとボタンを離し、操作したい Seat でクリックします。同じ接続の窓も一緒に切り替わります。[入力の所有者](../controls/wmc.md)を確認します。
- **VS Code や Edge が別のデスクトップに開く**　既存プロセスとの合流を疑います。Axial 内の端末から別プロファイルで起動して比較します。
- **OBS が起動しない**　`eglCreateWindowSurface failed` とメモリ上限の同時発生を確認します。起動できても共有候補が空なら [Portal と取得権限](../integrations/sharing.md)を確認します。

### Minecraft Java Edition で日本語が入力できない

端末で [Fcitx5 と Mozc](../integrations/desktop.md) の変換を確認します。次に **Mod + /** → `info Minecraft` → **Tab** → **Enter** でゲームの窓を選び、**Protocol** を確認します。

- **Xwayland**　変換の **Enter** でチャットが送信される場合は、Mozc で `nihon` → **Space** → **Ctrl + M** を試します。入力欄に「日本」が入ってから **Enter** で送信します。
- **Wayland**　ローマ字のままなら、`xwayland: true` を確認し、ランチャーを完全に終了してから X11 で起動し直します。Modrinth の例は `env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 XMODIFIERS=@im=fcitx modrinth-app` です。ゲームの **Protocol** が変わったか確認してください。

LWJGL 3.3.3 付属の GLFW 3.4.0 を使った入力試験では、Xwayland で確定文字が Enter より後に届き、Wayland では変換されませんでした。ゲームの版や Mod によって入力経路は変わります。

<a id="gtk-clipboard"></a>
### Seat を替えても前の画像が貼られる

Wayland 版 GTK 3 は同じプロセス内で前のコピー元を参照し続ける場合があります。貼り付け先を Seat ごとに別プロセスで開いて比較してください。[クリップボードと IME](../integrations/desktop.md)

## 遠隔操作

| 発生箇所 | 確認と対処 |
|---|---|
| 接続前 | [両端の版・鍵・UDP ポート](../integrations/rd.md)を照合します。ログイン画面と利用者の RD では鍵もアカウントも異なります。 |
| 一覧取得後 | `--probe --viewport NAME` で制御応答と最初の復号を確認します。Windows で緑一色なら更新後の `D3D11 AV1` ログと実表示を比較します。 |
| 日本語入力 | Windows で半角／全角が初回しか効かなければ Shell から切り替えます。記号だけずれる場合は配列を照合します。物理画面のロック中だけ起きる場合は Fcitx5 の D-Bus 経由と Wayland 経由を分けて記録します。 |

報告には版、GPU・ドライバー、解像度と Hz、対象 Seat、起きる最短手順、期待した結果と実際の結果、同じ時刻のログを添えます。[既知の課題](../../../todo.md)
