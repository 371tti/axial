# Axial を使い始める

[English](../en/guide.md) · [目次](../README.md) · [操作早見表](guide/controls.md) · [設定](guide/settings.md)

Axial は Linux 向けの Wayland コンポジタです。広いデスクトップにウィンドウを並べ、見たい場所へカメラを動かします。画面に映る範囲を **Viewport** と呼びます。

[インストール](#インストール) · [最初の操作](#最初の操作) · [更新と削除](#更新と削除) · [ソースからビルド](#ソースからビルドする)

## インストール

Arch Linux / CachyOS（x86_64）向けです。Vulkan 1.3 対応の GPU とドライバー、Wayland セッションを選べるログイン画面を用意してください。

> [!NOTE]
> 複数の GPU を使う構成は実機未確認です。

Ananicy-CPP が稼働中の環境では、パッケージのインストール時に優先度ルールを再読み込みします。CachyOS では `axial` と `axial-session` に niri と同じ `LowLatency_RT` が適用されます。Ananicy-CPP は任意で、自動的に有効化されません。

### ビルド済みパッケージ（Arch Linux / CachyOS、x86_64）

[最新リリース](https://github.com/371tti/axial/releases/latest) の **Assets** から **`install.sh`** をダウンロードし、保存したディレクトリで一般ユーザーとして実行します。ここでは **Super + Enter** で開く Alacritty もインストールします。

```bash
sudo pacman -S --needed alacritty
bash ./install.sh
```

スクリプトは同じ版のパッケージをダウンロードし、SHA-256 を確認してから `pacman` でインストールします。同じディレクトリに対応する `.pkg.tar.zst` があればそのファイルを使います。

### デスクトップを選ぶ

| 選択 | 初回ログイン時の環境 |
|---|---|
| **1** · Axial + Dux Modular Shell（DMS） | パネル、ランチャー、クリップボード履歴、スクリーンショット。DMS にウィンドウ操作とクリップボードへのアクセスを許可します。 |
| **2** または **Enter** · Axial のみ | パネルなしで起動します。既存の設定があればそのまま使います。 |

初回は [`~/.config/axial/config.yaml`](guide/settings.md#設定ファイルの選び方) を作成します。既存の設定を [DMS の初期設定](guide/settings.md#dux-modular-shelldmsの設定例)に置き換えるか聞かれたら、**Enter** で維持、**y** で番号付きのバックアップを作って置き換えます。

ChatGPT / Codex への登録は **Enter** で見送れます。許可すると [MCP](guide/viewport.md#axial-mcp) 経由で AI が既存のウィンドウを閲覧・操作できます。

<details>
<summary>インストールオプションと保存先</summary>

- `bash ./install.sh --dry-run` で変更内容を確認できます。`--dms` を付けると最初から DMS を選択します。
- 標準で `xorg-xwayland` を導入し、新規設定で X11 アプリを有効にします。Wayland だけで使う場合は `--no-xwayland` で省けます。[既存の X11 設定](guide/settings.md#x11-アプリを使う)は自動で書き換えません。
- 両インストーラーとも `axial`、`axial-session`、`axial-rd-server`、`axial-rd-client`、`axial-mcp` を `/usr/bin/` に配置します。インストール後はダウンロードしたファイルやソースを移動・削除できます。
- 旧ログイン項目 `/usr/local/bin/axial-session` の検出時は、先に `bash ./install.sh uninstall` を実行してください。

</details>

## 最初の操作

1. ログアウトし、ログイン画面で **Axial** を選びます。DMS を設定した場合は **Super + Space** でランチャー、**Super + V** でクリップボード履歴が開きます。
2. **Super + Enter** で Alacritty を開きます。Super は通常、Windows ロゴのキーです。
3. **Super** を押しながらマウスを動かします。ボタンは不要です。Super を離すと枠の内側が画面いっぱいに広がります。
4. 端末を見失ったら **Super + M** → `alac` → **Tab** → **Enter** で端末の場所へ戻れます。
5. **Super + /** でコマンドパレットを開き、`settings` → **Enter** で[設定画面](guide/settings.md#設定画面)を開きます。

ログイン前から Axial で画面表示や RD を使う場合は、[greetd と DMS Greeter](guide/greeter.md) を別途設定します。

**ログアウト**　作業を保存して、手元で **Ctrl + Alt + Esc** を押します。[DMS からログアウトしてログイン画面に戻れない場合](guide/workarounds.md#logout)も、このキーを使ってください。

## できること

既定のキーボードは日本語配列です。変更するには設定画面で **Keyboard** を選びます。

| やりたいこと | 手順 |
|---|---|
| ウィンドウを運ぶ、広げる、並べる | [図で見る操作方法](guide/controls.md) · [名前で検索・配置](guide/controls.md#wmc) |
| パネルやランチャーを追加する | [DMS とクリップボード履歴](guide/settings.md#シェルとアプリの起動) |
| 配色や動きを変える | [設定画面](guide/settings.md#設定画面) · [アニメーション](guide/settings.md#アニメーション) · [設定ファイル](guide/settings.md#設定ファイルの選び方) |
| キーや画面を設定する | [日本語入力](guide/settings.md#キーボードと日本語入力) · [複数モニターと回転](guide/settings.md#複数の物理出力) |
| 2 台のマウスでキーボードを共有する | [機器の割り当てと入力先の切り替え](guide/settings.md#物理入力の-seat) |
| 撮影・配信する | [PrintScreen と画面共有](guide/sharing.md) |
| 別の端末や AI から操作する | [リモートデスクトップ](guide/remote-desktop.md) · [MCP](guide/viewport.md#axial-mcp) |

## 更新と削除

- **リリース版の更新**　[新版の `install.sh`](https://github.com/371tti/axial/releases/latest) をダウンロードし、保存先で `bash ./install.sh` を実行します。先に削除する必要はありません。
- **ソース版の更新**　リポジトリで `git pull --ff-only` → `./install.sh` の順に実行します。
- **更新の反映**　インストールが完了したらログインし直します。
- **削除**　どちらのインストーラーでも `bash ./install.sh uninstall` で本体とログイン項目を削除します。個人設定・DMS・Xwayland は残ります。自動登録した MCP は登録時から変更していない場合に解除します。

## ソースからビルドする

一般ユーザーで実行します。`makepkg` が手元のソースからパッケージを作成します。不足している依存パッケージのインストールと、完成したパッケージの導入は `pacman` で確認してください。

```bash
sudo pacman -S --needed git base-devel python alacritty
git clone https://github.com/371tti/axial.git
cd axial
./install.sh
```

[デスクトップの選択](#デスクトップを選ぶ)はリリース版と共通です。インストールせずに試す場合は、別の仮想端末（TTY）にログインし、リポジトリで `./run.sh` を実行します。最初に開く Alacritty を閉じると終了します。
