# 画面共有とスクリーンショット

[English](../../en/guide/sharing.md) · [利用ガイド](../guide.md) · [設計仕様](../architecture.md)

## Discord で画面を共有する

Arch Linux では次のパッケージを入れ、PipeWire と WirePlumber が動作しているユーザーで起動します。

```sh
sudo pacman -S --needed xdg-desktop-portal-wlr xdg-desktop-portal-gtk pipewire wireplumber zenity grim
AXIAL_PORTAL=1 ./run.sh DP-5 60
```

他のセッションの Discord を終了し、Axial 内の端末から `discord --ozone-platform=wayland` を起動します。Discord の画面共有で「全画面」を選んだら、共有する **Viewport を一つ** 選びます。実画面は登録時のコネクター名に `-Viewport` が付きます。例えば `DP-5-Viewport`、`HDMI-A-1-Viewport` です。ヘッドレスの主画面は `Axial-1` です。例えば `./run.sh DP-5 60 --agent alice --agent bob` では `Axial-view-alice` と `Axial-view-bob` も選べます。仮想 Viewport にも通常の `wl_output` と Shell を提供します。

配信中は Portal のフレーム要求に合わせて、選択したカメラで合成した結果を更新します。取得先が DMA-BUF なら GPU 内でコピーします。`wl_shm` では実画面に提出した画像は各出力のページフリップ、カーソル除外など取得専用の画像は GPU 完了に合わせて読み戻します。ウィンドウ共有に対応した Portal では、対象ウィンドウの本体とサブサーフェスだけを取得できます。別ウィンドウが手前に重なっても映りません。

`run.sh` は専用 D-Bus で [Portal 設定](../../../session/xdg-desktop-portal/axial-portals.conf) と [Viewport 選択設定](../../../session/xdg-desktop-portal-wlr.ini) を読みます。`AXIAL_PORTAL=1` は wlr 未導入時にエラー終了し、`AXIAL_PORTAL=0` は専用バスを無効にします。独自ソケット用の `--capture` は Discord には不要です。

## スクリーンショット

`--screencopy` 有効時は端末からも `/usr/bin/grim` が使えます。単体起動ではロックされていない物理画面を対象とし、独立した RD・MCP の Viewport は含めません。出力名は実機に合わせてください。別のアプリが grim を起動した場合も同じ権限で撮影できます。

```bash
grim all.png
grim -o DP-5-Viewport one.png
grim -g "40,60 320x240" crop.png
```

**PrintScreen**（SysRq / Print）で `grim` が操作中の Viewport の PNG を保存します。保存先は `GRIM_DEFAULT_DIR`、XDG の画像フォルダ、作業ディレクトリの順です。撮影用に Axial が起動した grim にだけ専用の Wayland 接続を渡します。`run.sh` は grim または wlr があれば `--screencopy` を付けます。バイナリを直接起動するときは明示してください。

撮影後に Spectacle の編集画面を開くには、次の設定を既存の `config.yaml` に追加します。Spectacle は Xwayland で起動し、`grim` が撮影した PNG を標準入力から読み込みます。画像は編集画面で保存またはコピーしてください。`screenshot_editor: []` に戻すと従来どおり自動保存します。

```yaml
xwayland: true
shortcuts:
  screenshot_editor: [env, QT_QPA_PLATFORM=xcb, spectacle, --new-instance, --edit-existing, /dev/stdin]
```

## 共有できない場合

動画が止まる場合は `AXIAL_CAPTURE_TRACE=1 ./run.sh DP-5 60 2>capture.log` で起動します。`screencopy request` と `screencopy ready` の繰り返し、Viewport 番号、時刻の進みを確認できます。ログに画像は記録しません。

共有先が出ない場合は Axial の端末で以下を実行します。ビット 1 はモニター、ビット 2 はウィンドウの共有を示します。両方に対応していれば `u 3` です。

```sh
busctl --address="$DBUS_SESSION_BUS_ADDRESS" get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes
```

## 画面ロック

**画面ロック**は `ext-session-lock-v1` 対応の外部クライアントを Axial 内から起動します。ロックの対象は物理画面とその入力です。物理画面の共有は終了し、解除後は選び直す必要があります。**独立 Viewport への RD 接続・画面共有と個別ウィンドウの配信はロック中も続きます。** 同じ World を操作するため、RD での変更は手元にも反映されます。共有を残したくない場合は、ロック前に配信やサーバーを停止してください。認証はロッククライアントが担当します。クライアントが異常終了しても解除されないため、初回の実機確認は作業を保存したテスト用セッションで行ってください。

自動ロックのタイミングは Shell または外部のアイドル監視クライアントで設定します。`ext-idle-notify-v1` は Seat ごとに通知します。動画などが `idle-inhibit` を要求していても、対象が完全に隠れると抑止を解除します。入力専用の通知と手動ロックには影響しません。
