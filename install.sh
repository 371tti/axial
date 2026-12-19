#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
source "$root/packaging/install-common.sh"
installer 'Build from source' "$@"
echo 'Build        Local source with makepkg (no Axial binary download)'
begin_changes
command -v makepkg >/dev/null || fail 'Install base-devel to build the package.'
command -v python3 >/dev/null || fail 'Install Python 3.11 or later to prepare the package.'
step 1/2 'Preparing the local Arch package'
cd "$root"
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
python3 packaging/release.py local "$build"
step 2/2 'Building and installing with makepkg and pacman'
(cd "$build" && SRCDEST="$build" PKGDEST="$build" BUILDDIR="$build" makepkg --syncdeps --install)
installed
