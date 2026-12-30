# 画面共有・スクリーンショット・ロック

[English](../../en/integrations/sharing.md) · [目次](../index.md)

## Discord で共有する

Arch Linux / CachyOS では次を導入し、ログイン画面から Axial に入り直します。

```sh
sudo pacman -S --needed xdg-desktop-portal-wlr xdg-desktop-portal-gtk pipewire wireplumber zenity grim
```

1. PipeWire と WirePlumber を同じユーザーで動かします。ほかのセッションの Discord を終了し、Axial 内で `discord --ozone-platform=wayland` を起動します。
2. 「全画面」を選び、`DP-5-Viewport` など画面を一つ選びます。カメラの移動やズームも配信されます。ポータルで Window を選べる場合は、その Window とサブサーフェスだけが映ります。

`axial-session` と `run.sh` は grim または wlr があれば `--screencopy` を付けます。直接起動では明示します。Control 用の `--capture` は不要です。ソースからは別 TTY で `AXIAL_PORTAL=1 ./run.sh DP-5 60` のように出力名と Hz を指定します。`1` は [ポータル](../../../session/xdg-desktop-portal/axial-portals.conf)が不足すると停止し、`0` は専用バスを使いません。

## スクリーンショット

**PrintScreen** は操作中の Viewport 用の Wayland 接続を grim に渡します。PNG の保存先は `GRIM_DEFAULT_DIR`、XDG の画像フォルダ、作業ディレクトリの順です。単独起動の `/usr/bin/grim` はロックされていない物理画面を撮影できます。他のアプリが起動しても同じ権限です。独立した RD・MCP 画面は含みません。

```sh
grim all.png
grim -o DP-5-Viewport one.png
grim -g "40,60 320x240" crop.png
```

撮影後に Spectacle で編集する場合は [Xwayland](desktop.md) を有効にして次を設定します。編集後に保存またはコピーしてください。`screenshot_editor: []` で自動保存に戻ります。

```yaml
shortcuts:
  screenshot_editor: [env, QT_QPA_PLATFORM=xcb, spectacle, --new-instance, --edit-existing, /dev/stdin]
```

Flameshot は `flameshot gui` で Screenshot ポータルから撮影します。PrintScreen から起動する場合は `shortcuts.commands` の `SysRq` と `Print` に `[flameshot, gui]` を割り当てます。ポータル側で範囲を選ぶアプリには `slurp` も必要です。

## 共有できないとき

次の結果のビット 1 はモニター、2 は Window です。両方なら `u 3` です。

```sh
busctl --address="$DBUS_SESSION_BUS_ADDRESS" get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes
```

動画が止まる場合はログアウト後に TTY から `AXIAL_CAPTURE_TRACE=1 axial-session 2>capture.log` で起動し、`screencopy request` と `screencopy ready` の時刻と対象を確認します。

## 画面ロック

`ext-session-lock-v1` 対応クライアントを Axial 内で起動します。物理画面と入力をロックし、その画面の共有を終了します。解除後は共有先を選び直します。**独立 Viewport の RD・画面共有と個別 Window の配信は続きます。** 共有をすべて止めるには先に配信やサーバーを停止します。

認証はロッククライアントが行い、異常終了でも解除されません。初回は作業を保存して試してください。自動ロックは Shell か外部のアイドル監視で設定します。`ext-idle-notify-v1` は Seat 単位で通知します。動画などが完全に隠れると `idle-inhibit` の抑止は外れます。
