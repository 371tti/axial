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
    axial_bin=$2
    shift 2
    action=
    preview=false
    dms=false
    for arg in "$@"; do
        case $arg in
            install|uninstall)
                [[ -z $action ]] || fail 'Choose one action. Use --help for usage.'
                action=$arg ;;
            --dms) dms=true ;;
            --dry-run) preview=true ;;
            --help|-h)
                echo "Usage: bash $0 [install [--dms] | uninstall] [--dry-run]"
                echo 'Choose a desktop during setup or pass --dms to include Dux Modular Shell.'
                echo 'DMS adds a panel, launcher, clipboard history and grim screenshots. Existing settings are kept unless you choose to replace them.'
                echo 'Run install again to update. Use --dry-run to preview changes without downloading or writing files.'
                echo 'Uninstall keeps your personal settings.'
                exit 0 ;;
            *) fail "Unknown argument '$arg'. Use --help for usage." ;;
        esac
    done
    action=${action:-install}
    config_dir=${XDG_CONFIG_HOME:-$HOME/.config}/axial
    printf 'Action       %s\nSettings     %s\n' "$action" "$config_dir"
    if [[ $action == uninstall ]]; then
        ! $dms || fail 'Cannot use --dms with uninstall.'
        echo 'Keep         Personal settings and any installed DMS packages'
        return
    fi
    if ! $dms && ! $preview && [[ -t 0 ]]; then
        echo
        echo 'Choose your desktop'
        echo '  1) Axial + Dux Modular Shell (DMS)'
        echo '     Panel, app launcher, clipboard history and grim screenshots.'
        echo '     DMS can manage windows and read the clipboard.'
        echo '  2) Axial only (default)'
        echo '     Keep your current settings. New sessions start without a panel.'
        local choice
        while true; do
            read -r -p 'Desktop [1/2, Enter for 2] ' choice || exit 1
            case $choice in
                1) dms=true; break ;;
                2|'') break ;;
                *) echo 'Enter 1 or 2.' ;;
            esac
        done
    fi
    if $dms; then
        echo 'Desktop      Dux Modular Shell (dux-shell) and grim'
    else
        echo 'Desktop      Keep current settings (use --dms to include Dux Modular Shell)'
    fi
    if [[ -e $config_dir/config.yaml || -L $config_dir/config.yaml ]]; then
        echo 'Config       Keep existing config.yaml unless you confirm a backup and replacement'
    else
        echo 'Config       Create a complete config.yaml with editable defaults'
    fi
}

begin_changes() {
    if $preview; then
        echo 'Preview complete. No changes made.'
        exit 0
    fi
    command -v sudo >/dev/null || fail 'Install sudo and run the installer as your regular user.'
}

configure_desktop() (
    local config=$config_dir/config.yaml answer='' staged
    if $dms; then
        step DMS 'Setting up Dux Modular Shell and grim'
        if [[ ! -x /usr/bin/dms || ! -x /usr/bin/qs || ! -x /usr/bin/grim ]]; then
            command -v pacman >/dev/null || fail 'Install dux-shell, quickshell and grim first.'
            sudo pacman -S --needed dux-shell grim || fail 'DMS setup stopped before changing your settings.'
        fi
    fi
    if ! $dms && [[ -e $config || -L $config ]]; then
        echo "Keeping $config"
        return
    fi
    mkdir -p -- "$config_dir"
    staged=$(mktemp "$config_dir/.config.XXXXXXXX")
    trap 'if [[ -e $staged ]]; then unlink "$staged"; fi' EXIT
    # Only edit the bundled template, never parse or rewrite the user's YAML.
    if $dms; then
        "$axial_bin" --print-config | sed -E '
            s/^shell: .*/shell: [dms, run]/
            s|^shell_helpers: .*|shell_helpers: [/usr/bin/qs]|
            s|^clipboard_helpers: .*|clipboard_helpers: [/usr/bin/dms]|
            s/^theme: fixed/theme: relative/
            s/^  #   (Mod\+(Space|V): .*)/    \1/
        ' > "$staged"
    else
        "$axial_bin" --print-config > "$staged"
    fi
    "$axial_bin" --check-config --config "$staged"
    if ! cmp -s "$staged" "$config"; then
        if [[ -e $config || -L $config ]]; then
            if [[ -t 0 && -f $config && ! -L $config ]]; then
                printf 'The DMS preset replaces all settings in %s, including shortcuts and display rotation.\n' "$config"
                read -r -p 'Make a numbered backup and use the DMS preset? [y/N] ' answer || answer=
            fi
            if [[ ! $answer =~ ^([Yy]|[Yy][Ee][Ss])$ ]]; then
                echo "Kept $config. Merge the DMS settings manually to enable the shell."
                return
            fi
        fi
        mv -vT --backup=numbered -- "$staged" "$config"
    fi
    if ! $dms; then return; fi
    echo 'DMS starts with Axial at your next login. Avoid starting it separately through systemd.'
    echo 'Super+Space opens the launcher. Super+V opens clipboard history. Print Screen takes a screenshot.'
)

installed() {
    configure_desktop
    echo
    echo 'Axial is installed. Log out and choose Axial on the login screen.'
    if command -v alacritty >/dev/null; then
        echo 'Press Super+Enter to open Alacritty.'
    else
        echo 'Super+Enter needs Alacritty. Install it with sudo pacman -S alacritty or configure another terminal.'
    fi
    echo 'Press Ctrl+Alt+Esc to end the session.'
}
