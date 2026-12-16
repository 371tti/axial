#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

log=$(mktemp "${TMPDIR:-/tmp}/axial-test.XXXXXXXX.log")
printf 'Log: %s\n' "$log"
./run.sh "${1:-DP-5}" "${2:-60}" "${3:-30}" 2>&1 | tee "$log"
