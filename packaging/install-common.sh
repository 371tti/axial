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
    dms=false
    xwayland=true
    for arg in "$@"; do
        case $arg in
            install|uninstall)
                [[ -z $action ]] || fail 'Choose one action. Use --help for usage.'
                action=$arg ;;
            --dms) dms=true ;;
            --no-xwayland) xwayland=false ;;
            --dry-run) preview=true ;;
            --help|-h)
                echo "Usage: bash $0 [install [--dms] [--no-xwayland] | uninstall] [--dry-run]"
                echo 'X11 support via xwayland-satellite is included by default. Use --no-xwayland to skip it.'
                echo 'Choose a desktop during setup or pass --dms to include Dux Modular Shell.'
                echo 'DMS adds a panel, launcher, clipboard history and grim screenshots. Existing settings are kept unless you choose to replace them.'
                echo 'Run install again to update. Use --dry-run to preview changes without downloading or writing files.'
                echo 'Uninstall keeps your personal settings.'
                exit 0 ;;
            *) fail "Unknown argument '$arg'. Use --help for usage." ;;
        esac
    done
    if [[ $(uname -m) != x86_64 ]] || ! command -v pacman >/dev/null; then
        fail 'This installer requires Arch Linux or CachyOS on x86_64.'
    fi
    action=${action:-install}
    config_dir=${XDG_CONFIG_HOME:-$HOME/.config}/axial
    printf 'Action       %s\nSettings     %s\n' "$action" "$config_dir"
    if [[ $action == uninstall ]]; then
        ! $dms || fail 'Cannot use --dms with uninstall.'
        $xwayland || fail 'Cannot use --no-xwayland with uninstall.'
        echo 'Keep         Personal settings, Xwayland and DMS packages'
        uninstall
        exit 0
    fi
    echo 'Install      axial package via pacman (Axial, session, RD server and client, MCP server)'
    echo 'Commands     /usr/bin/'
    if $xwayland; then
        echo 'X11          xwayland-satellite (on demand, skip with --no-xwayland)'
    else
        echo 'X11          Skip xwayland-satellite'
    fi
    if legacy_session; then
        echo 'Detected an old checkout-based login session. Run this installer with uninstall first.'
        $preview || exit 1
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

# Only the old checkout launcher used these paths. Never remove a package's entry.
session_file=/usr/share/wayland-sessions/axial.desktop
legacy_session() {
    [[ -f $session_file && -f /usr/local/bin/axial-session ]] &&
        grep -Fxq 'Exec=/usr/local/bin/axial-session' "$session_file" &&
        grep -Fq '/target/session/axial"' /usr/local/bin/axial-session &&
        ! pacman -Qqo "$session_file" >/dev/null 2>&1
}

uninstall() {
    if pacman -Q axial >/dev/null 2>&1; then
        echo 'Remove       axial package and login entry via pacman'
        begin_changes
        sudo pacman -R axial
    elif legacy_session; then
        echo 'Remove       old login entry, /usr/local/bin/axial-session and /usr/local/bin/axial-mcp'
        begin_changes
        sudo rm -f -- "$session_file" /usr/local/bin/axial-session /usr/local/bin/axial-mcp
    else
        fail 'No axial package or checkout-based login session found.'
    fi
    configure_mcp
    echo 'Axial removed. Your settings are unchanged.'
}

mcp=/usr/bin/axial-mcp
registration=${CODEX_HOME:-$HOME/.codex}/.axial-mcp

configure_mcp() {
    local cli chatgpt answer existing current
    cli=$(command -v codex || true)
    if [[ -z $cli ]] && chatgpt=$(command -v chatgpt); then
        cli="$(dirname "$(readlink -f "$chatgpt")")/resources/codex"
    fi
    if [[ ! -x $cli ]]; then
        if [[ -n ${chatgpt:-} || -f $registration ]]; then
            echo "Codex CLI unavailable. Manage axial in ChatGPT's MCP settings." >&2
        fi
        return 0
    fi

    if [[ $action == uninstall ]]; then
        [[ -f $registration ]] || return 0
        if "$cli" mcp get axial --json | sha256sum --check --status "$registration"; then
            "$cli" mcp remove axial
        else
            echo "MCP registration missing or changed. Leaving settings untouched." >&2
        fi
        unlink "$registration"
        return 0
    fi

    [[ -t 0 ]] || return 0
    if [[ -z ${XDG_RUNTIME_DIR:-} ]]; then
        echo 'MCP registration skipped. Run ./install.sh in your login session with XDG_RUNTIME_DIR set.' >&2
        return 0
    fi
    if ! command -v jq >/dev/null; then
        echo 'Install jq to enable automatic MCP registration.' >&2
        return 0
    fi
    existing=$("$cli" mcp list --json | jq -r --arg mcp "$mcp" \
        '.[] | select(.name == "axial" or .transport.command == $mcp) | .name')
    if [[ -z $existing ]]; then
        echo 'ChatGPT Desktop / Codex can list, view and control shared windows through a temporary 1280x720 viewport.'
        read -r -p 'Register axial-mcp with keyboard and mouse access? [y/N] ' answer || return 0
        [[ $answer =~ ^([Yy]|[Yy][Ee][Ss])$ ]] || return 0
    elif [[ $existing == axial && -f $registration ]]; then
        current=$("$cli" mcp get axial --json)
        # Only refresh the runtime path for an unchanged installer-owned entry.
        sha256sum --check --status "$registration" <<< "$current" || return 0
        if jq -e '.transport.env.XDG_RUNTIME_DIR == env.XDG_RUNTIME_DIR' <<< "$current" >/dev/null; then
            return 0
        fi
    else
        echo "Keeping existing MCP registration: $existing"
        return 0
    fi

    # The MCP host filters the session environment before starting stdio servers.
    "$cli" mcp add axial --env "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR" -- "$mcp" --create 1280x720 --input
    "$cli" mcp get axial --json | sha256sum > "$registration"
    echo 'Log back into the updated Axial session before using MCP.'
}

configure_desktop() (
    local config=$config_dir/config.yaml answer='' staged preset=''
    local -a packages=()
    if $xwayland && [[ ! -x /usr/bin/xwayland-satellite || ! -x /usr/bin/Xwayland ]]; then
        packages+=(xwayland-satellite)
    fi
    if $dms && [[ ! -x /usr/bin/dms || ! -x /usr/bin/qs || ! -x /usr/bin/grim ]]; then
        packages+=(dux-shell grim)
    fi
    if ((${#packages[@]})); then
        step Desktop "Installing ${packages[*]}"
        sudo pacman -S --needed "${packages[@]}" || fail 'Desktop setup stopped before changing your settings.'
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
        preset='
            s/^shell: .*/shell: [dms, run]/
            s|^shell_helpers: .*|shell_helpers: [/usr/bin/qs]|
            s|^clipboard_helpers: .*|clipboard_helpers: [/usr/bin/dms]|
            s/^theme: fixed/theme: relative/
            s/^  #   (Mod\+(Space|V): .*)/    \1/
        '
    fi
    /usr/bin/axial --print-config | sed -E -e "s/^xwayland: (true|false)/xwayland: $xwayland/" -e "$preset" > "$staged"
    /usr/bin/axial --check-config --config "$staged"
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
    step MCP "Checking optional ChatGPT / Codex integration"
    configure_mcp
    echo
    echo 'Axial is installed. Log out and choose Axial on the login screen.'
    if command -v alacritty >/dev/null; then
        echo 'Press Super+Enter to open Alacritty.'
    else
        echo 'Super+Enter needs Alacritty. Install it with sudo pacman -S alacritty or configure another terminal.'
    fi
    echo 'Press Ctrl+Alt+Esc to end the session.'
}
