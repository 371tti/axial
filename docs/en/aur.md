# Submit axial-git to the AUR

[日本語](../jp/aur.md) · [Documentation](../README.md)

This guide is for maintainers. Publish only the [packaging files](../../packaging/aur/axial-git/) in a Git repository separate from Axial. Keep binaries out of the AUR.

## 1. Build before publishing

Start in the Axial repository root as a regular user on Arch Linux. The build fetches the public branch from GitHub, so local unpublished commits are excluded.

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

`makepkg -s` installs missing dependencies and builds Axial without installing it. The package includes Axial, the RD and MCP servers, the login entry, portal settings and example configurations. It excludes the RD client and leaves MCP registration to the user.

**Only if installing locally**, check ownership with `pacman -Qo /usr/share/wayland-sessions/axial.desktop`. If you used `install.sh` earlier, switch to a different session and run `./install.sh uninstall` from the original repository before switching to the package. The packaged MCP server is at `/usr/bin/axial-mcp`. Use `pacman -R axial-git` to remove the package later.

## 2. Register a public key with the AUR

Sign in to the [AUR](https://aur.archlinux.org/). If you have no registered key, create a dedicated key using the example below. Do not overwrite an existing key.

```bash
mkdir -p ~/.ssh
ssh-keygen -t ed25519 -f ~/.ssh/aur
cat ~/.ssh/aur.pub
```

Paste **only the public key (.pub)** into the SSH Public Key field of your account settings. Configure the corresponding host in `~/.ssh/config`.

```sshconfig
Host aur.archlinux.org
    User aur
    IdentityFile ~/.ssh/aur
    IdentitiesOnly yes
```

## 3. Publish

Check that [the package name](https://aur.archlinux.org/packages/axial-git) is still available. Continue in the same shell after step 1 succeeds. On the first connection, compare the SSH host key fingerprint against the official AUR site.

```bash
git -c init.defaultBranch=master clone ssh://aur@aur.archlinux.org/axial-git.git "$work/aur"
```

An empty repository warning is expected on first submission. If the repository has history, review it before proceeding and avoid overwriting it.

```bash
cp "$work"/{PKGBUILD,.SRCINFO,LICENSE,axial-session,axial.desktop} "$work/aur/"
git -C "$work/aur" add PKGBUILD .SRCINFO LICENSE axial-session axial.desktop
git -C "$work/aur" diff --cached
git -C "$work/aur" var GIT_AUTHOR_IDENT
```

Review the maintainer name and contact at the top of `PKGBUILD`, the Git author name and email, and the staged changes. The following `push` publishes the package.

```bash
git -C "$work/aur" commit -m "Package axial-git"
git -C "$work/aur" push -u origin master
```

Follow the [AUR submission guidelines](https://wiki.archlinux.org/title/AUR_submission_guidelines) for updates. Regenerate metadata with `makepkg --printsrcinfo > .SRCINFO` when the packaging or dependencies change. A VCS package needs no new submission solely for new upstream commits.
