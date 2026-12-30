# DMS・日本語入力・Xwayland

[English](../../en/integrations/desktop.md) · [目次](../index.md)

## Dux Modular Shell

[インストール](../getting-started/install.md)で **1** を選ぶか、ソースから `bash ./install.sh --dms` を実行します。既存の設定を残して追加する場合は、Arch Linux / CachyOS で `sudo pacman -S --needed dux-shell grim` を実行し、[設定例](../../../examples/dms.yaml)を `~/.config/axial/config.yaml` に統合してください。既存の `shortcuts.commands` に項目を追記し、DMS の systemd 自動起動を止めてから再ログインします。

- **Mod + Space** でランチャーを開閉します。端末では `dms ipc call launcher toggle` で確認できます。
- **Mod + V** で履歴を開き、項目を選び、貼り付け先で **Ctrl + V** を押します。**PrintScreen** は [grim で撮影](sharing.md)します。
- 通知の本文が隠れる場合はバー設定の **Notifications → Expand by default** または **Use standard popups** を有効にします。

DMS 2.2 の UI は `dms qs` で動きます。古い `shell_helpers: [/usr/bin/qs]` は `/usr/bin/dms` に変更します。[Shell の管理権限](../configuration/programs.md)は信頼する実行ファイルにだけ与えてください。

## クリップボード

通常のコピー（`CLIPBOARD`）と文字を選択して中クリックで貼る主選択（`PRIMARY`）は Seat ごとに別々です。DMS が履歴に保存するのは通常のコピーです。`clipboard_helpers` に絶対パスで登録すると、単独起動時もクリップボードと主選択を読み書きできます。`wl-paste --watch` や `wl-copy` を使う場合も必要な実行ファイルだけを追加し、再ログインします。

## Fcitx5 と Mozc

1. Fcitx5 と Mozc を導入して、Fcitx5 に Mozc を追加します。Axial の **Keyboard** で [配列](../configuration/input.md)と `ime: fcitx5` を確認します。`Fcitx5 (not found)` なら設定画面の `PATH` で `fcitx5` が見つかるようにします。
2. Axial は `gdbus` で Seat ごとの Wayland 接続を渡します。TTY でセッションバスがなければ起動コマンドの先頭に `dbus-run-session --` を付けます。子アプリには `GTK_IM_MODULE` を空、`QT_IM_MODULES` を `wayland;fcitx`、`QT_IM_MODULE` を `fcitx` に設定します。
3. 端末で `a` が 1 字だけ入ることを確認し、切り替えキーを押して `nihon` → Space → Enter で「日本」を確定します。

手元と RD・MCP のモードを分けるには Fcitx5 の **グローバルオプション → 動作 → 入力状態を共有する** を **いいえ**（`ShareInputState=No`）にします。別プロセスの端末を二つ使い、片方だけ切り替え、両方に `a` を打って確認します。MCP では `key` を使います。`text` は IME を経由しません。XIM や GTK・Qt の fcitx モジュールでは同じ入力欄の状態を共有することがあります。

Seat ごとに変換するには、アプリが操作中の Seat で `text-input-v3` を有効にする必要があります。Konsole などの Qt アプリで主 Seat からしか日本語を入力できない場合は、[Single-seat compatibility](../configuration/programs.md#seat-が一つしか扱えないアプリ) にそのアプリを追加し、アプリを再起動します。

## X11 アプリ

標準インストーラーは新規設定で Xwayland を有効にします。後から追加する場合は `sudo pacman -S --needed xorg-xwayland` を実行し、設定の最上位に `xwayland: true` を指定して再ログインします。端末で `echo "$DISPLAY"` と `xdpyinfo`（導入済みの場合）を確認します。

X11 アプリは固定画面 1 枚と操作用 Seat 一つを共有します。Wayland との貼り付けは X11 を操作している Seat が対象です。X11 アプリ同士は隔離されません。ソースからは [ビルド手順](../development/contributing.md)の `packaging/cargo.py` を使い、GTK 3 での大きな画像の転送に必要な修正を適用してください。
