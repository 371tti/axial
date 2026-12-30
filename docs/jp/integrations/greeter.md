# ログイン画面とログイン前の RD

[English](../../en/integrations/greeter.md) · [目次](../index.md)

**Experimental**。greetd は専用ユーザーの `axial greeter` とログイン後の `axial-session` を別々に起動します。ログイン用 RD で操作できるのは認証画面までです。OS にログインすると接続が切れ、デスクトップには[利用者の RD](rd.md)で接続し直します。

## greetd と DMS Greeter

Axial のインストールだけではログイン画面は変わりません。別 TTY で元に戻せるようにし、ほかのディスプレイマネージャーと同じ VT を同時に使わないでください。

1. greetd、DMS Greeter、Axial を導入し、`/usr/share/wayland-sessions/axial.desktop` の `Exec=/usr/bin/axial-session` を確認します。
2. ログイン画面だけに使う非 root ユーザー（例 `greeter`）を用意し、`sudo install -d -m 700 -o greeter /var/lib/axial-greeter` で保存先を作ります。greetd が渡す `GREETD_SOCK`、本人所有の非公開 `XDG_RUNTIME_DIR`（0700）、物理出力には libseat 経由の機器アクセスが必要です。
3. [設定例](../../../examples/greetd.toml)の `[default_session]` を `/etc/greetd/config.toml` に反映し、ユーザー名と実行パスを合わせます。既存の VT・サービス競合設定は維持します。まず RD なしで **Axial** にログインし、ログアウトで認証画面に戻ることを確認します。

例では DMS Greeter 2.2.2 のプレビュー用 `dms-greeter run` を使います。模擬 greetd でセッション開始要求まで確認済みですが、実機の PAM 認証と VT 切替は未確認です。他の UI では `axial greeter [オプション] -- 実行ファイル 引数…` を使います。UI はフォアグラウンドで greetd と通信し、セッション開始要求が通ったら終了します。UI が終了すると Axial も終了します。

通常の設定・ショートカット・WMC・MCP・Xwayland は使いません。キーボードの既定は `--layout jp --model jp106`、US 配列は `--layout us --model pc105` です。`--output` で端子、`--gpu` で GPU を選びます。

## 認証画面を共有する

既定では RD は無効です。遠隔操作は現地にも見え、ログイン画面の電源操作なども使えます。操作を許可できる相手に限ってください。[AV1 の要件](rd.md)は共通です。

1. 専用の RD パスワードを登録します。OS や利用者 RD のパスワードは流用しません。

   ```sh
   sudo -u greeter env XDG_CONFIG_HOME=/var/lib/axial-greeter/.config /usr/bin/axial-rd-server passwd login
   ```

2. 鍵の登録先を分けるため `/var/lib/axial-greeter/.config/axial/rd.yaml` に `port: 4434` を設定します。設定例の `axial greeter --` を `axial greeter --rd 192.168.1.10 --` に変更し、IP をホストの待受先に合わせます。
3. 次回の起動後にサーバーログの SHA-256 を照合し、一覧から既存画面を一つ選びます。

   ```sh
   axial-rd-client --port 4434 --list login@192.168.1.10
   axial-rd-client --port 4434 --viewport Axial-1 login@192.168.1.10
   ```

閲覧のみを含め同時に 1 接続です。新規画面やカメラ・管理操作は使えません。

- 遠隔操作中は現地の入力を混ぜません。現地の **Esc** で切断し、ログイン画面を作り直せます。RD で入力を送ってログインせず切断すると、入力欄を引き継がないよう画面を終了します。
- 遠隔操作がないときに現地でキーやボタンを押すと、入力を渡す前に閲覧を含めて RD を止めます。再開には現地で **Ctrl + Alt + Esc** を押します。
- `--rd` に `--headless 1280x720` を加えるとモニターなしで試せます。ログイン後には引き継ぎません。RD 起動失敗・異常終了時、物理画面では現地でログインでき、ヘッドレスではエラー終了します。greetd のログで設定の所有者・アカウント・ポート・AV1 を確認します。
