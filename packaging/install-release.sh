# Appended to install-common.sh with the package and digest from this build.
package='@PACKAGE@'
url='@URL@'
sha256='@SHA256@'

installer 'Arch Linux and CachyOS x86-64-v3  /  v@VERSION@' "$@"

local_package="$(dirname -- "${BASH_SOURCE[0]}")/$package"
printf 'Package      %s\n' "$package"
if [[ -f $local_package ]]; then
    printf 'Local file   %s\n' "$local_package"
else
    printf 'Download     %s\n' "$url"
fi
echo 'Review the package and dependencies in pacman before confirming.'
begin_changes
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
