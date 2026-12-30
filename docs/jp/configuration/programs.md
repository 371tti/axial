# アプリ、シェル、リモートアクセス

[English](../../en/configuration/programs.md) · [目次](../index.md)

## アプリと起動キー

[設定画面](settings.md)の **Applications** で行を開きます。**Apply** で確定、**Cancel** または **Esc** で中止、**Remove** で登録を削除します。

- **Terminal** で端末と起動キーをまとめて変更できます。既定の **Home + Enter** がこの端末を開きます。**Mod + Enter** は別のコマンドなので **Launch and media keys** で変更します。
- **Launch and media keys → Add** でキーを記録し、**Launch** で実行ファイルを選びます。`foot --title "My terminal"` のように、空白を含む引数や `#` で始まる引数を引用符で囲みます。シェル展開はありません。**Media** は組み込み操作、**Unbind** は標準動作の解除です。
- **Command palette → Add** で [WMC](../controls/wmc.md) の起動キーと初期入力を指定します。`"move "` の末尾の空白を残すと、そのまま対象を入力できます。
- **Screenshot editor** は標準入力から PNG を読むコマンドを指定します。**Save directly** で[直接保存](../integrations/sharing.md)に戻します。Print Screen への独自割り当てが優先されます。

次の例では端末を foot に替えても **Mod + Enter** は Alacritty のままです。`commands` はマップ全体を置き換えるので、残したい割り当ても書きます。

```yaml
terminal: [foot, --title, "My terminal"]
shortcuts:
  commands:
    Mod+Enter: [alacritty]
    Mod+E: [dolphin]
    F13: play_pause
    BTN_SIDE: previous
    MicMute: null
```

音量は `wpctl` で 5% ずつ変更し、上限は 100% です。再生操作は同じ D-Bus セッションの MPRIS プレーヤーに届きます。再生中、次に一時停止中を優先します。[キーと操作名](../reference/config.md#shortcuts)

## Seat が一つしか扱えないアプリ

手元で使えるアプリに RD や MCP から入力できないときは、次の手順で自動判定を上書きします。

1. WMC の `info #1` などで対象を選び、**Copy path** で Wayland に接続している実行ファイルのパスを取得します。
2. **Applications → Single-seat compatibility → Add** に貼り付け、**Apply** を押します。
3. アプリを完全に終了して起動します。新しい接続には主 Seat だけが見えます。クリックや WMC で操作する Seat を切り替えて確認します。他の Seat のクリップボードや IME 入力欄へのアクセスは増えません。戻すには **Remove** 後にアプリを再起動します。

## セッションとシェル

**Session → Desktop shell** に起動コマンドを設定し、再ログインします。起動スクリプトを使う場合は `exec` でシェルに置き換えます。シェルが終了しても Axial は動作を続けます。[DMS、X11、クリップボード](../integrations/desktop.md)の設定も参照してください。

- **Trusted shell helpers** に登録したシェルの直接の子は、ウィンドウの操作・終了、クリップボードと主選択の読み書き、ロックキー状態の取得ができます。汎用ランタイムを指定するとそこで動くコードにも権限が及びます。シェルを空欄に戻す前に登録を外します。
- **Clipboard access** に登録すると、単独で起動したときも選択内容の読み書きを許可します。どちらにも信頼する実行ファイルだけを指定します。

## 別のデスクトップに開く場合

VS Code や Edge は同じプロファイルで実行中のプロセスに要求を転送することがあります。別セッションのアプリを終了するか、Axial 内で一時プロファイルを試します。次の例は実行ごとに新しいディレクトリを作り、普段の設定やログイン状態を引き継ぎません。

```sh
code --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/code.XXXXXXXX")" .
microsoft-edge-dev --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/edge.XXXXXXXX")" about:blank
```

## リモートアクセス

[**Remote access**](../../assets/screenshots/remote.png) で **Screen capture** をオンにして Axial を起動します。これを無効にする場合は先に **Remote desktop** をオフにします。

- [RD](../integrations/rd.md) を初めて有効にすると待受先はローカルの `127.0.0.1` です。IP を変えるか無効にすると Axial が起動したサーバーへの接続が切れます。手動起動したサーバーはそのままです。
- [Axial MCP](../integrations/mcp.md) をオフにすると操作用 Seat を返却し、閲覧も終了します。他のアプリの画面取得は続きます。移動時間とタイムアウトは次の `axial-mcp` 起動時に読み、ホスト引数が優先されます。
