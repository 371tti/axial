# Axial を使い始める

[English](../en/guide.md) · [操作早見表](guide/controls.md) · [設定](guide/settings.md)

Axial は Linux 向けの Wayland コンポジタです。広いデスクトップにウィンドウを並べ、見たい場所へカメラを動かします。画面に映る範囲を **Viewport** と呼びます。

## インストール

Vulkan 1.3 対応の GPU とドライバー、Wayland セッションを選べるログイン画面が必要です。

どちらのインストーラーも `bash ./install.sh --dry-run` で変更内容を事前に確認できます。削除するときも個人設定は残ります。

通常のインストール中にデスクトップを選びます。

新規インストールでは、どちらを選んでも `~/.config/axial/config.yaml` に全設定項目を書き出します。ファイルのパスや接続先などを指定してから使う項目はコメントにしています。

- **1 — Axial + DMS**　パネル、ランチャー、クリップボード履歴、スクリーンショットをまとめて導入します。DMS にウィンドウ操作とクリップボードへのアクセスを許可します。
- **2 — Axial のみ**　Enter で選択します。今の設定を維持し、新規環境ではパネルなしで起動します。

既存の `config.yaml` がある場合、1 を選んでも上書きの確認で Enter を押すと設定は変わりません。`y` を選ぶと以前の設定を `config.yaml.~1~` などに退避し、[DMS の初期設定](guide/settings.md#dux-modular-shelldmsの設定例)に置き換えます。

### ビルド済みパッケージ（Arch Linux / CachyOS、x86_64）

[Releases](https://github.com/371tti/axial/releases) の **Assets** から `install.sh` をダウンロードし、保存先で一般ユーザーとして実行します。ソース版から切り替える場合は、先に元のリポジトリで `./install.sh uninstall` を実行してください。

```bash
sudo pacman -S --needed alacritty
bash ./install.sh
```

同じ版のパッケージを取得し、SHA-256 を確認してから `pacman` でインストールします。同じフォルダーに対応する `.pkg.tar.zst` があればそれを使います。更新時は新版のスクリプトを実行し、削除には `bash ./install.sh uninstall` を使います。

### ソースからビルドする

Arch Linux / CachyOS では、Rust と Cargo（未導入なら `sudo pacman -S rust`）を用意してから次を実行します。

```bash
sudo pacman -S --needed git base-devel shader-slang vulkan-icd-loader vulkan-headers \
  mesa seatd libinput libevdev systemd-libs dbus libxkbcommon cairo wayland alacritty
```

一般ユーザーで実行します。ログイン時にこのディレクトリを使うので、インストール後も残してください。

```bash
git clone https://github.com/371tti/axial.git
cd axial
./install.sh
```

ChatGPT / Codex への登録を聞かれたら、**Enter** で見送れます。許可すると AI が既存のウィンドウを閲覧・操作できます。

## 最初の操作

1. ログアウトし、ログイン画面で **Axial** を選びます。DMS を設定した場合は **Super + Space** でランチャー、**Super + V** でクリップボード履歴が開きます。
2. **Super + Enter** で Alacritty を開きます。Super は通常、Windows ロゴのキーです。
3. **Super** を押しながらマウスを動かします。ボタンは不要です。Super を離すと薄い青枠の中が画面いっぱいに戻ります。
4. 端末を見失ったら **Super + M** → `alac` → **Tab** → **Enter** で端末の場所へ戻れます。

**Ctrl + Alt + Esc** で Axial のセッションを終了します。先に作業を保存してください。

## できること

キーや画面の設定は [設定例](../../config.yaml) を参考に `~/.config/axial/config.yaml` に書きます。既定は日本語配列です。

| やりたいこと | 手順 |
|---|---|
| ウィンドウを運ぶ、広げる、並べる | [図で見る操作方法](guide/controls.md) · [名前で検索・配置](guide/controls.md#wmc) |
| パネルやランチャーを追加する | [DMS とクリップボード履歴](guide/settings.md#シェルとアプリの起動) |
| キーや画面を設定する | [日本語入力](guide/settings.md#キーボードと日本語入力) · [複数モニターと回転](guide/settings.md#複数の物理出力) |
| 撮影・配信する | [PrintScreen と画面共有](guide/sharing.md) |
| 別の端末や AI から操作する | [リモートデスクトップ](guide/remote-desktop.md) · [MCP](guide/viewport.md#axial-mcp) |

<details>
<summary>ソース版を試す・更新・削除</summary>

- **試す**　別の仮想端末（TTY）にログインし、リポジトリで `./run.sh` を実行します。最初に開く Alacritty を閉じると終了します。
- **更新**　リポジトリで `git pull --ff-only` → `./install.sh` の順に実行し、ログインし直します。
- **削除**　`./install.sh uninstall` でログイン項目、ランチャー、MCP サーバーを削除します。

</details>
