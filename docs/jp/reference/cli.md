# コマンド・環境変数・ファイル

[English](../../en/reference/cli.md) · [目次](../index.md)

`axial [オプション] [-- コマンド 引数…]`。末尾にクライアントを指定するとその終了でセッションも終了します。物理画面を切り替えずに試すには次を実行します。

```sh
axial --list-gpus
axial --check-config --config ./config.yaml
axial --headless 1280x720 --hz 60 --duration 10
```

## 起動オプション

| オプション | 効果 |
|---|---|
| `--config FILE` / `--print-config` | 今回の設定ファイル / コメント付き既定値を出力して終了 |
| `--mod KEY` / `--grid WxH` | `AXIAL_MOD` / `AXIAL_GRID` より優先。環境変数は YAML より優先 |
| `--probe DEVICE` | DRM カードでフレームバッファの確保を検査。画面切り替えなし |
| `--output NAME` / `--hz N` | コネクターと Hz。例は `--output card1-DP-1 --hz 165` |
| `--secondary NAME HZ X Y` | 追加画面の [World](../concepts/world.md) 原点を指定。複数回可。CLI の配置は保存済みの出力構成を置き換える |
| `--gpu NODE` | 描画用の DRM カードか render ノードを必須にする |
| `--headless WxH` | 仮想出力を作成。既定60 Hz、TTY 不要 |
| `--capture` / `--no-capture` | ローカルの[取得ソケット](../api/control.md)を有効 / 無効化 |
| `--screencopy` | grim・Portal 向けの Wayland 取得を有効化 |
| `--agent NAME` | 名前付き Seat と Viewport を追加。複数回可。seat0 への外部入力はヘッドレス限定 |
| `--stats` / `--stats-csv FILE` | [統計](../development/performance.md)の重畳 / 新規 CSV へ記録 |
| `--duration N` | 指定秒数で終了。正の整数 |

## ファイルを探す

設定は `$XDG_CONFIG_HOME/axial/`（通常 `~/.config/axial/`）、ソケットは `$XDG_RUNTIME_DIR` です。配布パッケージの例は `/usr/share/doc/axial/examples/` にあります。

| 対象 | 開く・検査する |
|---|---|
| [config.yaml](../../../config.yaml) | `axial settings` / `axial --check-config`。情報画面は `axial info` |
| [wmc.yaml](../../../wmc.yaml) | `axial wmc --check-config`。パレットは [Mod + /](../controls/wmc.md) |
| [rd.yaml](../../../rd.yaml) | `axial-rd-server --check-config`。接続は [axial-rd-client](../integrations/rd.md) |
| [greetd](../integrations/greeter.md) | `axial greeter --help`。ユーザー設定とは別のセッション |
| [MCP](../integrations/mcp.md) | `axial-mcp --help`。標準入出力はホストが使う |

[ログイン用ランチャー](../../../packaging/aur/axial-git/axial-session)は専用の D-Bus セッションを作り、`XDG_CURRENT_DESKTOP=Axial` と `XDG_SESSION_TYPE=wayland` を設定します。
