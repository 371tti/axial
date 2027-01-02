#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

# ./run.sh [OUTPUT [HZ [SECONDS]]]  または  ./run.sh --headless 1280x720 --agent alice ...
# 先頭がオプションなら、検証や任意のクライアント起動用にそのまま Axial へ渡す。
if [[ ! ${1:-} =~ ^(-|wmc$|settings$|info$|report$) ]]; then
    args=()
    if (( $# )); then args+=(--output "$1"); shift; fi
    if [[ $# -gt 0 && $1 != -* ]]; then
        args+=(--hz "$1")
        shift
    fi
    if [[ $# -gt 0 && $1 != -* ]]; then
        args+=(--duration "$1")
        shift
    fi
    set -- "${args[@]}" "$@" -- alacritty
fi

if [[ ${AXIAL_VALIDATION:-0} == 1 ]]; then
    export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
    export VK_LAYER_VALIDATE_SYNC=1
fi

python3 packaging/cargo.py build --locked -p axial -p axial-ui -p axial-rd-server -p axial-mcp
launch=("${CARGO_TARGET_DIR:-target}/debug/axial")
# Keep D-Bus activation local to Axial even if another desktop owns the user bus.
for arg in "$@"; do
    case $arg in
        --) break ;;
        wmc|settings|info|report|--list-gpus|--probe|--probe=*|--check-config|--print-config|--help|-h|--version|-V) exec "${launch[@]}" "$@" ;;
    esac
done
if [[ -x /usr/bin/grim || -x /usr/lib/xdg-desktop-portal-wlr ]]; then set -- --screencopy "$@"; fi
case ${AXIAL_PORTAL:-auto} in
    0) exec "${launch[@]}" "$@" ;;
    1|auto) ;;
    *) echo 'AXIAL_PORTAL must be 0, 1 or auto' >&2; exit 1 ;;
esac
if [[ ! -x /usr/lib/xdg-desktop-portal-wlr ]]; then
    echo 'Axial: install xdg-desktop-portal-wlr for screen sharing' >&2
    if [[ ${AXIAL_PORTAL:-auto} == 1 ]]; then exit 1; fi
fi
if [[ ! -x /usr/lib/xdg-desktop-portal ]]; then
    echo 'Axial: install xdg-desktop-portal for global shortcuts and sharing' >&2
    if [[ ${AXIAL_PORTAL:-auto} == 1 ]]; then exit 1; fi
    exec "${launch[@]}" "$@"
fi
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET
export XDG_CURRENT_DESKTOP=Axial XDG_SESSION_TYPE=wayland
export XDG_CONFIG_DIRS="$PWD/session:${XDG_CONFIG_DIRS:-/etc/xdg}"
export XDG_DATA_DIRS="$PWD/session:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export AXIAL_WLR_CONFIG="$PWD/session/xdg-desktop-portal-wlr.ini"
exec dbus-run-session -- env AXIAL_PRIVATE_BUS=1 "${launch[@]}" "$@"
