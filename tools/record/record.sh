#!/usr/bin/env bash
# Run from the repository root. All user state belongs to this take.
set -euo pipefail
case "$3" in
    all|keys|visible|mouse|state|wmc|demo) hz=60 ;;
    # Read back at 60 fps even when the two MCP clients request frames between ticks.
    mcp|live) hz=120 ;;
    *) echo "Unknown scene: $3" >&2; exit 2 ;;
esac
bin=$(realpath "$1")
out=$(realpath -m "$2")
mkdir -p "$out"
run=$(mktemp -d "$out/run.XXXXXX")
trap 'rm -rf "$run"' EXIT
mkdir -p "$run/home/Projects" "$run/home/.config"
cp tools/axial_socket.py "$run/home/Projects"
cp tools/record/config.yaml "$run/home/Projects"
cp tools/record/dawn.svg images/social-preview.png "$run/home/Projects"
if [[ "$3" != mcp && "$3" != live ]]; then sed -i s/230/390/ "$run/home/Projects/config.yaml"; fi
echo "Session $run"
env -i HOME="$run/home" XDG_RUNTIME_DIR="$run" TMPDIR="$run" PATH="$(dirname "$bin"):/usr/bin" \
    LANG=en_US.UTF-8 LC_ALL=C.UTF-8 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=Axial \
    XCURSOR_THEME=Adwaita XCURSOR_SIZE=32 GTK_THEME=Adwaita:dark ADW_DEBUG_COLOR_SCHEME=prefer-dark GDK_BACKEND=wayland \
    GIO_USE_VFS=local NO_AT_BRIDGE=1 TERM=xterm-256color PYTHONPATH="$PWD/tools:$PWD/tests/cases" \
    OUT="$out" SCENE="$3" dbus-run-session -- python3 -Bu tools/headless.py "$bin" tools/record "$out" \
    '{"headless":"1920x1080","seats":["seat0","Desk"],"hz":'"$hz"',"loops":1'"${4:+,\"gpu\":\"$4\"}"'}' case
