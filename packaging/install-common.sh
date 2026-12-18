#!/usr/bin/env bash
set -euo pipefail

fail() {
    printf '\nAxial could not continue. %s\n' "$*" >&2
    exit 1
}

step() {
    printf '\n[%s] %s\n' "$1" "$2"
}

installer() {
    printf 'Axial  /  %s\n' "$1"
    shift
    action=
    preview=false
    for arg in "$@"; do
        case $arg in
            install|uninstall)
                [[ -z $action ]] || fail 'Choose only one action, install or uninstall.'
                action=$arg ;;
            --dry-run) preview=true ;;
            --help|-h)
                echo "Usage: bash $0 [install|uninstall] [--dry-run]"
                echo 'Run install again to update. Use --dry-run to preview changes without downloading or writing files.'
                echo 'Uninstall keeps your personal settings.'
                exit 0 ;;
            *) fail "Unknown argument '$arg'. Use --help for usage." ;;
        esac
    done
    action=${action:-install}
    printf 'Action       %s\nSettings     %s/axial (kept)\n' "$action" "${XDG_CONFIG_HOME:-$HOME/.config}"
}

begin_changes() {
    if $preview; then
        echo 'Preview complete. No changes made.'
        exit 0
    fi
    command -v sudo >/dev/null || fail 'Install sudo and run the installer as your regular user.'
}

installed() {
    echo
    echo 'Axial is installed. Log out and choose Axial on the login screen.'
    if command -v alacritty >/dev/null; then
        echo 'Press Super+Enter to open Alacritty.'
    else
        echo 'Super+Enter needs Alacritty. Install it with sudo pacman -S alacritty or configure another terminal.'
    fi
    echo 'Press Ctrl+Alt+Esc to end the session.'
}
