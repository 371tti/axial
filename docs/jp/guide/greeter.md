# ログイン前の Axial と RD

[English](../../en/guide/greeter.md) · [利用ガイド](../guide.md) · [通常の RD](remote-desktop.md)

ログイン画面とデスクトップは**別の Axial** で動きます。ログイン用 RD の認証で操作できるのはログイン画面までです。そこで OS にログインすると接続が切れます。デスクトップに入るには、利用者が有効にした RD に改めて接続してください。

```text
greetd
  ├─ greeter 専用ユーザー → axial greeter → ログイン画面 ＋ 任意の RD
  │                         認証成功 → UI 終了 → RD と Axial 終了
  └─ ログインしたユーザー → axial-session → 通常の Axial ＋ 利用者の RD
                            ログアウト → 新しいログイン画面へ
```

## greetd と DMS Greeter

実験的な機能です。Axial のインストールだけではディスプレイマネージャーは切り替わりません。別の TTY から元に戻せるようにして、使用中のログイン画面と同じ VT で同時に起動しないでください。

1. greetd、ログイン用の Wayland UI、Axial を用意します。利用者のセッション一覧に `/usr/share/wayland-sessions/axial.desktop` があり、`Exec=/usr/bin/axial-session` を指すことを確認します。
2. ログイン画面だけに使う非 root アカウントを用意します。例は `greeter` です。この UID で他のアプリを動かさないでください。greetd が `GREETD_SOCK` を渡し、セッションに本人所有の非公開の `XDG_RUNTIME_DIR`（0700）、物理出力には libseat 経由の機器アクセスが必要です。
3. [設定例](../../../examples/greetd.toml)では DMS 用の保存先を `sudo install -d -m 700 -o greeter /var/lib/axial-greeter` で準備します。パッケージの例は `/usr/share/doc/axial/examples/greetd.toml` にあります。既存の VT とサービスの競合設定を保ち、`/etc/greetd/config.toml` の `[default_session]` に、実際のアカウント名と実行パスを反映してください。
4. まず RD なしで起動し、ログイン画面で **Axial** を選びます。ログアウト後にログイン画面に戻ることも確認します。

DMS Greeter 2.2.2 の[標準ランチャー](https://github.com/duxlabs-dev/dux-greeter/blob/v2.2.2/core/internal/launcher/compositor.go)は `--command axial` を受け付けません。例では Axial から `dms-greeter run` をフォアグラウンドで起動します。[上流ではプレビュー用](https://github.com/duxlabs-dev/dux-greeter/blob/v2.2.2/core/cmd/dms-greeter/shellapp.go)の経路です。実際の UI と模擬 greetd で `axial.desktop` の起動要求まで確認しました。実機の PAM 認証と VT 切り替えは未確認です。標準ランチャーの設定同期も前提にしていません。

他の UI には `axial greeter [オプション] -- 実行ファイル 引数…` を使います。UI 自身が [greetd の IPC](https://man.archlinux.org/man/greetd-ipc.7.en) を使い、セッション開始要求が通ったら終了する必要があります。バックグラウンド化すると Axial も終了します。通常の `config.yaml`、出力配置、ショートカット、WMC、MCP、Xwayland は使いません。キーボードは既定で `--layout jp --model jp106`、US 配列の例は `--layout us --model pc105` です。`--output` でコネクター、`--gpu` で GPU を選べます。

## ログイン用 RD を有効にする

既定では待ち受けません。ログイン画面には利用者名や電源操作が表示され、遠隔操作は現地の画面にも見えます。実機の操作を許せる相手にだけ、信頼できるネットワークで開放してください。[通常の RD と同じ AV1 要件](remote-desktop.md)があります。

1. 例の保存先でログイン画面専用の RD アカウントを作ります。OS やデスクトップ用 RD のパスワードを流用しないでください。

   ```sh
   sudo -u greeter env XDG_CONFIG_HOME=/var/lib/axial-greeter/.config /usr/bin/axial-rd-server passwd login
   ```

2. 鍵の登録先が重複しないように、`/var/lib/axial-greeter/.config/axial/rd.yaml` に `port: 4434` を設定します。利用者側は既定の UDP 4433 を使えます。設定例の `axial greeter --` を `axial greeter --rd 192.168.1.10 --` に変更し、IP はホストの実際の待受アドレスに置き換えます。次にログイン画面を起動したときから有効です。
3. サーバーログの公開鍵 SHA-256 を照合し、**既存の画面**を選びます。下の 2 行目は一覧の名前に合わせます。

   ```sh
   axial-rd-client --port 4434 --list login@192.168.1.10
   axial-rd-client --port 4434 --viewport Axial-1 login@192.168.1.10
   ```

共有できるのは現在の画面 1 枚で、閲覧のみを含めて同時に 1 接続です。新規画面、カメラ操作、管理コマンドは使えません。

| 操作 | 結果 |
|---|---|
| 遠隔操作中に現地のキーやボタンを押す | 入力は混ぜません。現地の **Esc** で接続を切り、ログイン画面を作り直せます。 |
| RD で入力を送ったあと、ログインせずに切断する | 入力欄を次の人に渡さないように、そのログイン画面を終了します。 |
| 遠隔操作がないとき、現地でキーやボタンを押す | 入力を渡す前に閲覧を含めて RD を停止します。再び RD を受け付けるには現地で **Ctrl + Alt + Esc** を押し、ログイン画面を作り直します。 |

モニターのない試験には `--headless 1280x720` を `--rd` と併用できます。仮想画面はログイン後に引き継がれません。通常の `axial-session` は物理画面を使います。

RD サーバーの起動に失敗した場合や、サーバーが予期せず終了した場合、物理画面では現地でログインを続けられます。`--headless` と `--rd` の併用時は、操作できない画面を残さずエラー終了します。専用アカウント、設定の所有者、ポート、AV1 のエラーを greetd のログで確認してください。
