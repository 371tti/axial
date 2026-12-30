# DMS, input methods and Xwayland

[日本語](../../jp/integrations/desktop.md) · [Contents](../index.md)

## Dux Modular Shell

Choose **1** during [installation](../getting-started/install.md), or run `bash ./install.sh --dms` from source. To keep existing settings on Arch Linux / CachyOS, run `sudo pacman -S --needed dux-shell grim` and merge the [example](../../../examples/dms.yaml) into `~/.config/axial/config.yaml`. Append bindings to the existing `shortcuts.commands`. Disable separate DMS startup through systemd and log in again.

- **Mod + Space** toggles the launcher. Test with `dms ipc call launcher toggle` in a terminal.
- Open history with **Mod + V**, select an entry and press **Ctrl + V** in the destination. **PrintScreen** [captures with grim](sharing.md).
- For hidden notification bodies, enable **Notifications → Expand by default** or **Use standard popups** in bar settings.

DMS 2.2 runs its UI as `dms qs`. Replace `/usr/bin/qs` in older `shell_helpers` settings with `/usr/bin/dms`. Grant [shell privileges](../configuration/programs.md) only to trusted executables.

## Clipboard

Each seat has separate regular copy (`CLIPBOARD`) and select-to-middle-click (`PRIMARY`) selections. DMS saves regular copies to history. Executables listed by absolute path in `clipboard_helpers` can read and write both selections even when launched independently. For `wl-paste --watch` or `wl-copy`, add only the programs you need and log in again.

## Fcitx5 and Mozc

1. Install Fcitx5 and Mozc, then add Mozc in Fcitx5. Check the [layout](../configuration/input.md) and `ime: fcitx5` in Axial's **Keyboard** settings. For `Fcitx5 (not found)`, make `fcitx5` available on the settings app's `PATH`.
2. Axial uses `gdbus` to pass a Wayland connection per seat. On a TTY without a session bus, prefix the launch command with `dbus-run-session --`. Child apps receive an empty `GTK_IM_MODULE`, `QT_IM_MODULES` set to `wayland;fcitx` and `QT_IM_MODULE` set to `fcitx`.
3. Check that typing `a` inserts one character in a terminal. Toggle the input method and type `nihon` → Space → Enter to commit 日本.

For independent local, RD and MCP modes, set Fcitx5 **Global Options → Behavior → Share Input State** to **No** (`ShareInputState=No`). Open terminals in separate processes, toggle one and type `a` in both. Test MCP with `key` because `text` bypasses the IME. XIM and GTK or Qt fcitx modules may share state within the same field.

For independent conversion per seat, the app must enable `text-input-v3` on the active seat. If a Qt app such as Konsole accepts Japanese input only from the primary seat, add it to [Single-seat compatibility](../configuration/programs.md#apps-that-support-one-seat) and restart the app.

## X11 applications

The default installer enables Xwayland in new configurations. To add it later run `sudo pacman -S --needed xorg-xwayland`, set top-level `xwayland: true` and log in again. Check `echo "$DISPLAY"` and `xdpyinfo` if installed.

X11 apps share one fixed screen and one controlling seat. Clipboard transfers with Wayland use the seat controlling X11. X11 apps are not isolated from each other. For source builds use `packaging/cargo.py` in the [build instructions](../development/contributing.md) to include the fixes for large image transfers with GTK 3.
