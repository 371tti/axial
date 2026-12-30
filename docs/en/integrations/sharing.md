# Screen sharing, screenshots and locking

[日本語](../../jp/integrations/sharing.md) · [Contents](../index.md)

## Share in Discord

On Arch Linux / CachyOS install these packages and log back into Axial from the login screen.

```sh
sudo pacman -S --needed xdg-desktop-portal-wlr xdg-desktop-portal-gtk pipewire wireplumber zenity grim
```

1. Run PipeWire and WirePlumber under the same user. Quit Discord in other sessions and start `discord --ozone-platform=wayland` inside Axial.
2. Select the entire screen option and one viewport such as `DP-5-Viewport`. The stream follows camera movement and zoom. If the portal offers a window picker, a window stream shows only that window and its subsurfaces.

`axial-session` and `run.sh` add `--screencopy` when grim or wlr is installed. Specify it for direct launches. Control's `--capture` is unnecessary. From source, run `AXIAL_PORTAL=1 ./run.sh DP-5 60` on another TTY with your output name and refresh rate. `1` stops on missing [portal](../../../session/xdg-desktop-portal/axial-portals.conf) dependencies. `0` skips the dedicated bus.

## Screenshots

**PrintScreen** passes grim a Wayland connection for the active viewport. PNG destinations in order are `GRIM_DEFAULT_DIR`, the XDG pictures folder and the working directory. Standalone `/usr/bin/grim` can capture unlocked physical displays even when another app launches it. Independent RD and MCP displays are excluded.

```sh
grim all.png
grim -o DP-5-Viewport one.png
grim -g "40,60 320x240" crop.png
```

To edit in Spectacle after capture, enable [Xwayland](desktop.md) and add the following. Save or copy the result in the editor. Restore automatic saving with `screenshot_editor: []`.

```yaml
shortcuts:
  screenshot_editor: [env, QT_QPA_PLATFORM=xcb, spectacle, --new-instance, --edit-existing, /dev/stdin]
```

Flameshot uses the Screenshot portal via `flameshot gui`. To launch it from PrintScreen, bind both `SysRq` and `Print` to `[flameshot, gui]` in `shortcuts.commands`. Applications that request region selection from the portal also need `slurp`.

## If sharing fails

In the result below, bit 1 represents monitors and 2 represents windows. Expect `u 3` for both.

```sh
busctl --address="$DBUS_SESSION_BUS_ADDRESS" get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes
```

If video freezes, log out and launch `AXIAL_CAPTURE_TRACE=1 axial-session 2>capture.log` on a TTY. Compare timestamps and targets for `screencopy request` and `screencopy ready`.

## Screen locking

Start an `ext-session-lock-v1` client inside Axial. This locks physical displays and their input, ending shares of those displays. Select the source again after unlocking. **Independent viewport RD sessions, shares of those viewports and individual window streams continue.** Stop streams and servers first to end all sharing.

The lock client authenticates the user. If it crashes the screen stays locked. Save your work before the first test. Configure automatic locking in your shell or an external idle monitor. `ext-idle-notify-v1` reports per seat. A completely hidden video surface loses its `idle-inhibit` effect.
