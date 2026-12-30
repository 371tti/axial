# インストールと初回ログイン

[目次](../index.md)

Arch Linux / CachyOS（x86_64）、Vulkan 1.3 対応の GPU とドライバー、Wayland セッションを選べるログイン画面が必要です。配布バイナリは x86-64-v3 向けです。複数 GPU の同時出力は実機未確認です。

## インストール方法

どの方法でも、既定の **Super + Enter** で端末を開くには `sudo pacman -S --needed alacritty` で Alacritty を導入します。

| 方法 | 手順 |
|---|---|
| リリース版 | [最新リリース](https://github.com/371tti/axial/releases/latest) の Assets から `install.sh` を保存し、下のコマンドを実行します。 |
| AUR | `paru -S axial-git` を実行します。[DMS・X11](../integrations/desktop.md) と [MCP の登録](../integrations/mcp.md)は別途設定します。 |
| 現在のソース | [ソースを取得](../development/contributing.md)し、リポジトリのルートで下のコマンドを実行します。 |

## リリース版とソース版のインストーラー

```sh
bash ./install.sh --dry-run
bash ./install.sh
```

一般ユーザーで実行します。リリース版は同じ版のパッケージを保存先で探し、なければダウンロードします。SHA-256 を照合してから pacman が確認を求めます。

- **1** でパネルやランチャーを備えた [DMS](../integrations/desktop.md) と grim を導入します。DMS の初期設定では、ウィンドウの管理とクリップボードの読み書きを DMS に許可します。**Enter** は Axial 単体です。パネルのない背景だけでも起動は正常です。
- DMS の初期設定への置き換えを聞かれたら、**Enter** で既存設定を維持し、DMS を手動で設定します。`y` は番号付きバックアップを作ってから置き換えます。新規設定では Xwayland を有効にします。省く場合は `--no-xwayland` を指定します。
- [MCP](../integrations/mcp.md) の登録は任意です。入力を許可すると既存ウィンドウも操作できます。保留する場合は **Enter** を押します。

## 初回ログインと基本操作

1. ログイン画面で **Axial** を選びます。**Super + Enter** で端末を開きます。Super は通常 Windows ロゴのキーです。
2. **Super** だけを押してマウスを動かします。薄い枠が次に映る範囲です。離すとその位置に戻って等倍になります。
3. **Super + Ctrl + Alt + 矢印** で隣の窓を選びます。画面外ならカメラが追いかけます。端末を見失ったら **Super + M** → `alac` → **Tab** → **Enter** の順に入力すると、端末のある場所に移ります。
4. **Super + /** → `settings` → **Enter** で[設定](../configuration/settings.md)を開きます。キーボードの既定は日本語配列です。

[カメラの移動とウィンドウの操作（47 秒）](../../assets/axial-controls.mp4)

[操作別の手順](../controls/windows.md) · [ログイン前から RD を使う](../integrations/greeter.md)

## 更新と削除

作業を保存し、手元で **Ctrl + Alt + Esc** を押すとセッションが終了します。

- 更新は新版のインストーラーを実行し、再ログインします。ソース版では `git pull --ff-only` の後に `./install.sh` を実行します。RD は[両端の通信規約](../api/rd.md)を揃えます。
- `bash ./install.sh uninstall` は本体とログイン項目を削除します。個人設定、DMS、Xwayland は残ります。自動登録した MCP は未変更のときだけ解除されます。
