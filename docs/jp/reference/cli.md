# コマンド・環境変数・ファイル

[目次](../index.md)

起動形式は `axial [オプション] [-- コマンド 引数…]` です。末尾にクライアントを指定すると、その終了時にセッションも終了します。物理画面を切り替えずに試すには次を実行します。

```sh
axial --list-gpus
axial --check-config --config ./config.yaml
axial --headless 1280x720 --hz 60 --duration 10
```

`axial report [-o FILE]` は[不具合報告用の診断ログ](../troubleshooting/problems.md#issue-に診断ログを添付する)を表示します。`-o` または `--output` で新しいファイルに保存できます。

## 起動オプション

| オプション | 効果 |
|---|---|
| `--config FILE` / `--print-config` | 今回使う設定ファイルを指定します。後者はコメント付きの既定値を出力して終了します。 |
| `--mod KEY` / `--grid WxH` | `AXIAL_MOD` / `AXIAL_GRID` より優先されます。環境変数は YAML より優先されます。 |
| `--probe DEVICE` | 画面を切り替えずに、DRM カードでフレームバッファを確保できるか確認します。 |
| `--output NAME` / `--hz N` | `--output card1-DP-1 --hz 165` のように端子と Hz を指定します。 |
| `--secondary NAME HZ X Y` | 追加画面の [World](../concepts/world.md) 原点を指定します。複数回指定できます。CLI の配置は保存済みの出力構成を置き換えます。 |
| `--gpu NODE` | 指定した DRM カードか render ノードを描画に使います。使えなければ起動できません。 |
| `--headless WxH` | 仮想出力を作成します。既定は 60 Hz で、TTY は不要です。 |
| `--capture` / `--no-capture` | ローカルの[取得ソケット](../api/control.md)を有効または無効にします。 |
| `--screencopy` | grim・Portal 向けに Wayland の画面取得を有効にします。 |
| `--agent NAME` | 名前付きの Seat と Viewport を追加します。複数回指定できます。seat0 への外部入力はヘッドレス時に限ります。 |
| `--stats` / `--stats-csv FILE` | [統計](../development/performance.md)を画面に重ねて表示するか、新しい CSV に記録します。 |
| `--duration N` | 指定した秒数で終了します。正の整数を指定してください。 |

## ファイルを探す

設定は `$XDG_CONFIG_HOME/axial/`（通常 `~/.config/axial/`）、ソケットは `$XDG_RUNTIME_DIR` です。配布パッケージの例は `/usr/share/doc/axial/examples/` にあります。

| 対象 | 開く・検査する |
|---|---|
| [config.yaml](../../../config.yaml) | `axial settings` / `axial --check-config`。情報画面は `axial info` で開きます。 |
| [wmc.yaml](../../../wmc.yaml) | `axial wmc --check-config`。パレットは [Mod + /](../controls/wmc.md) で開きます。 |
| [rd.yaml](../../../rd.yaml) | `axial-rd-server --check-config`。接続には [axial-rd-client](../integrations/rd.md) を使います。 |
| [greetd](../integrations/greeter.md) | `axial greeter --help`。ログイン画面はユーザーセッションとは別に動作します。 |
| [MCP](../integrations/mcp.md) | `axial-mcp --help`。標準入出力はホストが使います。 |

[ログイン用ランチャー](../../../packaging/aur/axial-git/axial-session)は専用の D-Bus セッションを作り、`XDG_CURRENT_DESKTOP=Axial` と `XDG_SESSION_TYPE=wayland` を設定します。
