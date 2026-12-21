# Axial を使い始める

[English](../en/guide.md) · [操作早見表](guide/controls.md) · [設定](guide/settings.md)

Axial は Linux 向けの Wayland コンポジタです。広いデスクトップにウィンドウを並べ、見たい場所へカメラを動かします。画面に映る範囲を **Viewport** と呼びます。

[インストール](#インストール) · [最初の操作](#最初の操作) · [目的別ガイド](#できること)

## インストール

> [!WARNING]
> **v0.2.0 の GPU 互換性**
>
> - 開発に使用している **NVIDIA GeForce RTX 4070 SUPER** で動作確認済みです。
> - **Mesa** の Vulkan ドライバーを使った画面出力は、まだ実機で確認できていません。今後、検証と対応を予定しています。
> - **複数の GPU にまたがる同時出力**は今後対応予定です。現在、複数の画面を同時に使えるのは同じ GPU（同一 DRM カード）に接続されている場合に限ります。例えば、ノート PC の内蔵画面と外部モニターを別々の GPU が駆動する場合、両方を同時には使えません。

Vulkan 1.3 対応の GPU とドライバー、Wayland セッションを選べるログイン画面が必要です。

Arch Linux / CachyOS（x86_64）では、ビルド済み版もソース版も `pacman` で同じ `axial` パッケージをインストールします。`axial`、`axial-session`、`axial-rd-server`、`axial-rd-client`、`axial-mcp` は `/usr/bin/` に入ります。インストール後はリポジトリを移動・削除できます。

`bash ./install.sh --dry-run` で変更内容を確認できます。旧インストーラーのログイン項目（`/usr/local/bin/axial-session`）が検出された場合だけ、先に `bash ./install.sh uninstall` を実行してください。個人設定は残ります。

どちらのインストーラーも標準で `xwayland-satellite` を導入し、新規設定で X11 アプリを有効にします。Wayland だけで使う場合は `bash ./install.sh --no-xwayland` で省けます。既存の設定を使う場合は [X11 アプリの設定](guide/settings.md#x11-アプリを使う)を確認してください。

### ビルド済みパッケージ（Arch Linux / CachyOS、x86_64）

[Releases](https://github.com/371tti/axial/releases) の **Assets** から `install.sh` をダウンロードし、保存先で一般ユーザーとして実行します。

```bash
sudo pacman -S --needed alacritty
bash ./install.sh
```

同じ版のパッケージを取得し、SHA-256 を確認してから `pacman` でインストールします。同じフォルダーに対応する `.pkg.tar.zst` があればそれを使います。更新時は新版のスクリプトを実行し、削除には `bash ./install.sh uninstall` を使います。

### ソースからビルドする

一般ユーザーで実行します。`makepkg` が手元のソースからパッケージを作成します。不足している依存パッケージのインストールと、完成したパッケージの導入は `pacman` で確認してください。

```bash
sudo pacman -S --needed git base-devel python alacritty
git clone https://github.com/371tti/axial.git
cd axial
./install.sh
```

### デスクトップを選ぶ

新規インストールでは、どちらのデスクトップを選んでも `$XDG_CONFIG_HOME/axial/config.yaml`（通常は `~/.config/axial/config.yaml`）に全設定項目を書き出します。ファイルのパスや接続先などを指定してから使う項目はコメントにしています。

- **1 — Axial + DMS**　パネル、ランチャー、クリップボード履歴、スクリーンショットをまとめて導入します。DMS にウィンドウ操作とクリップボードへのアクセスを許可します。
- **2 — Axial のみ**　Enter で選択します。今の設定を維持し、新規環境ではパネルなしで起動します。

既存の `config.yaml` がある場合、1 を選んでも上書きの確認で Enter を押すと設定は変わりません。`y` を選ぶと以前の設定を `config.yaml.~1~` などに退避し、[DMS の初期設定](guide/settings.md#dux-modular-shelldmsの設定例)に置き換えます。

ChatGPT / Codex への登録を聞かれたら、**Enter** で見送れます。許可すると AI が既存のウィンドウを閲覧・操作できます。

## 最初の操作

1. ログアウトし、ログイン画面で **Axial** を選びます。DMS を設定した場合は **Super + Space** でランチャー、**Super + V** でクリップボード履歴が開きます。
2. **Super + Enter** で Alacritty を開きます。Super は通常、Windows ロゴのキーです。
3. **Super** を押しながらマウスを動かします。ボタンは不要です。Super を離すと薄い青枠の中が画面いっぱいに戻ります。
4. 端末を見失ったら **Super + M** → `alac` → **Tab** → **Enter** で端末の場所へ戻れます。
5. **Super + /** でコマンドパレットを開き、`settings` → **Enter** で[設定画面](guide/settings.md#設定画面)を開きます。

**ログアウト**　作業を保存して、手元で **Ctrl + Alt + Esc** を押します。[DMS からログアウトしてログイン画面に戻れない場合](guide/workarounds.md#logout)も、このキーを使ってください。

## できること

既定のキーボードは日本語配列です。変更するには設定画面で **Keyboard** を選びます。

| やりたいこと | 手順 |
|---|---|
| ウィンドウを運ぶ、広げる、並べる | [図で見る操作方法](guide/controls.md) · [名前で検索・配置](guide/controls.md#wmc) |
| パネルやランチャーを追加する | [DMS とクリップボード履歴](guide/settings.md#シェルとアプリの起動) |
| 配色や動きを変える | [設定画面](guide/settings.md#設定画面) · [アニメーション](guide/settings.md#アニメーション) · [設定ファイル](guide/settings.md#設定ファイルの選び方) |
| キーや画面を設定する | [日本語入力](guide/settings.md#キーボードと日本語入力) · [複数モニターと回転](guide/settings.md#複数の物理出力) |
| 撮影・配信する | [PrintScreen と画面共有](guide/sharing.md) |
| 別の端末や AI から操作する | [リモートデスクトップ](guide/remote-desktop.md) · [MCP](guide/viewport.md#axial-mcp) |

<details>
<summary>ソース版を試す・更新・削除</summary>

- **試す**　別の仮想端末（TTY）にログインし、リポジトリで `./run.sh` を実行します。最初に開く Alacritty を閉じると終了します。
- **更新**　リポジトリで `git pull --ff-only` → `./install.sh` の順に実行し、ログインし直します。
- **削除**　どちらのインストーラーでも `bash ./install.sh uninstall` でパッケージとログイン項目を削除します。自動登録した MCP の設定は、登録時から変更していない場合に解除します。

</details>
