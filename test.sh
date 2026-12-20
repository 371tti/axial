#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

if (( $# == 0 )); then set -- --help; fi
case ${1:-} in
    display|DP-*|HDMI-*|eDP-*)
        if [[ $1 == display ]]; then shift; fi
        log=$(mktemp "${TMPDIR:-/tmp}/axial-test.XXXXXXXX.log")
        printf 'Log: %s\n' "$log"
        ./run.sh "${1:-DP-5}" "${2:-60}" "${3:-30}" 2>&1 | tee "$log"
        ;;
    *) exec python3 -EB tests/verify.py "$@" ;;
esac
