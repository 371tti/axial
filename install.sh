#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
action=${1:-install}
if [[ $# -gt 1 || ( $action != install && $action != uninstall ) ]]; then
    echo "Usage: $0 [install|uninstall]" >&2
    exit 2
fi

session_dir=/usr/share/wayland-sessions
session_file=$session_dir/axial.desktop
launcher=/usr/local/bin/axial-session

case $action in
    install)
        command -v cargo >/dev/null || { echo 'cargo is required' >&2; exit 1; }
        sudo install -d -m 755 "$session_dir" /usr/local/bin
        cd "$root"
        cargo build --release --locked -p axial -p axial-rd-server -p axial-mcp
        install -d "$root/target/session"
        install -m 755 "${CARGO_TARGET_DIR:-target}/release/"{axial,axial-rd-server,axial-mcp} "$root/target/session/"
        sudo install -m 755 /dev/stdin "$launcher" <<EOF
#!/usr/bin/env bash
set -euo pipefail
cd '$root'
export XDG_CURRENT_DESKTOP=Axial XDG_SESSION_TYPE=wayland
export XDG_CONFIG_DIRS="\$PWD/session:\${XDG_CONFIG_DIRS:-/etc/xdg}"
export XDG_DATA_DIRS="\$PWD/session:\${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export AXIAL_WLR_CONFIG="\$PWD/session/xdg-desktop-portal-wlr.ini"
args=()
if [[ -x /usr/lib/xdg-desktop-portal-wlr ]]; then args+=(--screencopy); fi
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
        echo "Installed Axial session. Edit $launcher to change the default output and refresh rate."
        ;;
    uninstall)
        sudo rm -f "$session_file" "$launcher"
        echo 'Removed Axial session entry and launcher.'
        ;;
esac
