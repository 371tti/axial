#!/usr/bin/env bash
# The release build pins the package and digest from the same build.
set -euo pipefail

package='@PACKAGE@'
url='@URL@'
sha256='@SHA256@'

if [[ $(uname -m) != x86_64 ]] || ! command -v pacman >/dev/null; then
    echo 'This installer requires Arch Linux or CachyOS on x86_64.' >&2
    exit 1
fi
if [[ -f /usr/share/wayland-sessions/axial.desktop ]] && ! pacman -Qqo /usr/share/wayland-sessions/axial.desktop >/dev/null 2>&1; then
    echo 'Remove the source installation with ./install.sh uninstall in its repository first.' >&2
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
local_package="$(dirname -- "${BASH_SOURCE[0]}")/$package"
if [[ -f $local_package ]]; then
    cp -- "$local_package" "$tmp/$package"
else
    curl --fail --location --proto '=https' --show-error --progress-bar "$url" -o "$tmp/$package"
fi
cd "$tmp"
printf '%s  %s\n' "$sha256" "$package" | sha256sum --check
sudo pacman -U "$tmp/$package"
echo 'Log out and choose Axial on the login screen. Super+Enter opens Alacritty if installed.'
