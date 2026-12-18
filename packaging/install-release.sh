# Appended to install-common.sh with the package and digest from this build.
package='@PACKAGE@'
url='@URL@'
sha256='@SHA256@'

installer 'Arch Linux and CachyOS x86_64  /  v@VERSION@' /usr/share/doc/axial/examples/dms.yaml /usr/bin/axial "$@"
if [[ $(uname -m) != x86_64 ]] || ! command -v pacman >/dev/null; then
    fail 'This installer requires Arch Linux or CachyOS on x86_64.'
fi
if [[ $action == uninstall ]]; then
    pacman -Q axial >/dev/null 2>&1 || fail 'No axial package found. For a source installation run ./install.sh uninstall in its repository.'
    echo 'Remove       axial package and login entry via pacman'
    begin_changes
    sudo pacman -R axial
    echo 'Axial removed. Your settings are unchanged.'
    exit 0
fi

local_package="$(dirname -- "${BASH_SOURCE[0]}")/$package"
printf 'Package      %s\nIncludes     Axial session, RD server and client, MCP server\n' "$package"
if [[ -f $local_package ]]; then
    printf 'Local file   %s\n' "$local_package"
else
    printf 'Download     %s\n' "$url"
fi
echo 'Review the package and dependencies in pacman before confirming.'
begin_changes
if [[ -f /usr/share/wayland-sessions/axial.desktop ]] && ! pacman -Qqo /usr/share/wayland-sessions/axial.desktop >/dev/null 2>&1; then
    fail 'A source installation already exists. In the original repository run ./install.sh uninstall, then retry here.'
fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if [[ -f $local_package ]]; then
    step 1/3 'Using the package next to this installer'
    cp -- "$local_package" "$tmp/$package"
else
    step 1/3 'Downloading the package'
    curl --fail --location --proto '=https' --show-error --progress-bar "$url" -o "$tmp/$package" ||
        fail "Download $package from the same release, put it next to this script and retry."
fi
step 2/3 'Checking SHA-256'
(cd "$tmp" && printf '%s  %s\n' "$sha256" "$package" | sha256sum --check) ||
    fail 'Checksum mismatch. Discard the package and download it again from the same release.'
step 3/3 'Installing with pacman'
sudo pacman -U "$tmp/$package" || fail 'pacman did not complete the installation. Review its output above.'
installed
