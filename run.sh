#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

# ./run.sh [OUTPUT [HZ [SECONDS]]]  または  ./run.sh --headless 1280x720 --agent alice ...
# 先頭がオプションなら、検証や任意のクライアント起動用にそのまま Axial へ渡す。
if [[ ${1:-} != -* ]]; then
    args=(--output "${1:-DP-5}")
    if (( $# )); then shift; fi
    if [[ $# -gt 0 && $1 != -* ]]; then
        args+=(--hz "$1")
        shift
    else
        args+=(--hz 165)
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

exec cargo run --locked --bin axial -- "$@"
