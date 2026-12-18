#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
source "$root/packaging/install-common.sh"
installer 'Build from source' "$root/examples/dms.yaml" "$root/target/session/axial" "$@"

session_dir=/usr/share/wayland-sessions
session_file=$session_dir/axial.desktop
launcher=/usr/local/bin/axial-session
mcp=/usr/local/bin/axial-mcp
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
        rm -f "$registration"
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

if ! $preview && command -v pacman >/dev/null && pacman -Qqo "$session_file" >/dev/null 2>&1; then
    fail 'The login entry belongs to a package. Manage it with pacman before using the source installer.'
fi

case $action in
    install)
        printf 'Build        Axial, RD server and MCP server\nKeep         %s (required at login)\n' "$root"
        printf 'Install      %s\n             %s\n             %s\n' "$session_file" "$launcher" "$mcp"
        begin_changes
        command -v cargo >/dev/null || fail 'Install Rust and Cargo first.'
        command -v slangc >/dev/null || fail 'Install shader-slang to compile the shaders.'
        step 1/3 'Building release binaries with Cargo'
        cd "$root"
        cargo build --release --locked -p axial -p axial-rd-server -p axial-mcp
        step 2/3 'Installing the login session and MCP server'
        sudo install -d -m 755 "$session_dir" /usr/local/bin
        install -d "$root/target/session"
        release=${CARGO_TARGET_DIR:-target}/release
        install -m 755 "$release/"{axial,axial-rd-server} "$root/target/session/"
        sudo install -m 755 "$release/axial-mcp" "$mcp"
        sudo install -m 755 /dev/stdin "$launcher" <<EOF
#!/usr/bin/env bash
set -euo pipefail
cd '$root'
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET
export XDG_CURRENT_DESKTOP=Axial XDG_SESSION_TYPE=wayland
export XDG_CONFIG_DIRS="\$PWD/session:\${XDG_CONFIG_DIRS:-/etc/xdg}"
export XDG_DATA_DIRS="\$PWD/session:\${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export AXIAL_WLR_CONFIG="\$PWD/session/xdg-desktop-portal-wlr.ini"
args=()
if [[ -x /usr/bin/grim || -x /usr/lib/xdg-desktop-portal-wlr ]]; then args+=(--screencopy); fi
exec dbus-run-session -- env AXIAL_PRIVATE_BUS=1 "$root/target/session/axial" "\${args[@]}"
EOF
        sudo install -m 644 /dev/stdin "$session_file" <<'EOF'
[Desktop Entry]
Name=Axial
Comment=Axial Wayland compositor
Exec=/usr/local/bin/axial-session
Type=Application
DesktopNames=Axial
EOF
        step 3/3 'Checking optional ChatGPT / Codex integration'
        configure_mcp
        installed
        ;;
    uninstall)
        printf 'Remove       %s\n             %s\n             %s\n' "$session_file" "$launcher" "$mcp"
        begin_changes
        configure_mcp
        sudo rm -f "$session_file" "$launcher" "$mcp"
        echo 'Removed Axial session entry, launcher and axial-mcp.'
        ;;
esac
