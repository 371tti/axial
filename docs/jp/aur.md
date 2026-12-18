# axial-git を AUR に登録する

[English](../en/aur.md) · [ドキュメント一覧](../README.md)

メンテナー向けの手順です。[配布用ファイル](../../packaging/aur/axial-git/)だけを Axial 本体とは別の Git リポジトリで公開します。AUR にバイナリは送りません。

## 1. 公開前にビルドする

Arch Linux の一般ユーザーで、Axial のリポジトリ直下から実行します。GitHub の公開ブランチを取得するので、ローカルの未公開コミットはビルドに入りません。

```bash
sudo pacman -S --needed base-devel git openssh
recipe="$PWD/packaging/aur/axial-git"
work=$(mktemp -d)
cp "$recipe"/{PKGBUILD,.SRCINFO,LICENSE,axial-session,axial.desktop} "$work/"
(
  set -e
  cd "$work"
  makepkg -s
  makepkg --printsrcinfo > .SRCINFO
  pacman -Qlp "$(makepkg --packagelist | grep '/axial-git-[0-9r]')"
)
```

`makepkg -s` は不足する依存パッケージをインストールします。Axial 自体はインストールしません。パッケージには本体、RD サーバー、MCP サーバー、ログイン項目、Portal 設定と設定例が入ります。RD クライアントと MCP の自動登録は含みません。

**手元で導入する場合のみ**、先に `pacman -Qo /usr/share/wayland-sessions/axial.desktop` で所有元を確認します。以前の `install.sh` で導入した場合は、別のセッションから元のリポジトリで `./install.sh uninstall` を実行してからパッケージに切り替えます。パッケージ版の MCP は `/usr/bin/axial-mcp` です。導入後の削除には `pacman -R axial-git` を使います。

## 2. AUR アカウントに公開鍵を登録する

[AUR](https://aur.archlinux.org/) にログインします。登録済みの鍵がなければ、次の例で専用鍵を作ります。既存の鍵は上書きしないでください。

```bash
mkdir -p ~/.ssh
ssh-keygen -t ed25519 -f ~/.ssh/aur
cat ~/.ssh/aur.pub
```

アカウント設定の SSH Public Key に **公開鍵（.pub）だけ**を登録します。`~/.ssh/config` の該当ホストに次の設定を使います。

```sshconfig
Host aur.archlinux.org
    User aur
    IdentityFile ~/.ssh/aur
    IdentitiesOnly yes
```

## 3. 公開する

[同名パッケージ](https://aur.archlinux.org/packages/axial-git)が未登録か確認し、手順 1 が成功したら同じシェルで実行します。初回接続時は SSH ホスト鍵の指紋を AUR の公式サイトと照合してください。

```bash
git -c init.defaultBranch=master clone ssh://aur@aur.archlinux.org/axial-git.git "$work/aur"
```

空のリポジトリという警告は初回なら正常です。既存の履歴がある場合は先に確認し、上書きしないでください。

```bash
cp "$work"/{PKGBUILD,.SRCINFO,LICENSE,axial-session,axial.desktop} "$work/aur/"
git -C "$work/aur" add PKGBUILD .SRCINFO LICENSE axial-session axial.desktop
git -C "$work/aur" diff --cached
git -C "$work/aur" var GIT_AUTHOR_IDENT
```

`PKGBUILD` 冒頭のメンテナー名と連絡先、Git の作者名とメールアドレス、差分が公開してよい内容か確認します。次の `push` で初めて公開されます。

```bash
git -C "$work/aur" commit -m "Package axial-git"
git -C "$work/aur" push -u origin master
```

以後は [AUR 投稿ガイドライン](https://wiki.archlinux.org/title/AUR_submission_guidelines) に従い、配布手順や依存関係を変更したときに `makepkg --printsrcinfo > .SRCINFO` で再生成します。Git 版では上流のコミットが増えただけなら投稿は不要です。
