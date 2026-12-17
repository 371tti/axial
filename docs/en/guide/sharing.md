# Screen sharing and screenshots

[日本語](../../jp/guide/sharing.md) · [User guide](../guide.md) · [Architecture](../architecture.md)

## Share a screen in Discord

On Arch Linux, install the packages below. Run Axial as the user running PipeWire and WirePlumber.

```sh
sudo pacman -S --needed xdg-desktop-portal-wlr xdg-desktop-portal-gtk pipewire wireplumber zenity grim
AXIAL_PORTAL=1 ./run.sh DP-5 60
```

Quit Discord in other sessions. In an Axial terminal, run `discord --ozone-platform=wayland`. Choose **Entire Screen** in Discord, then select **one viewport**. Physical viewports use the connector name followed by `-Viewport`, such as `DP-5-Viewport` or `HDMI-A-1-Viewport`. The primary headless output is `Axial-1`. Starting with `./run.sh DP-5 60 --agent alice --agent bob` adds `Axial-view-alice` and `Axial-view-bob`. Virtual viewports also have a regular `wl_output` and shell.

Axial updates the composited view as the portal requests frames. DMA-BUF copies stay on the GPU. For `wl_shm`, readback follows the page flip for presented images or GPU completion for capture-only images such as those excluding the cursor. Portals supporting individual windows can capture the window and its subsurfaces without including overlapping windows.

`run.sh` loads the [portal settings](../../../session/xdg-desktop-portal/axial-portals.conf) and [viewport chooser](../../../session/xdg-desktop-portal-wlr.ini) on a private D-Bus. `AXIAL_PORTAL=1` fails if the wlr backend is missing. `AXIAL_PORTAL=0` disables the private bus. Discord does not need the local socket option `--capture`.

## Screenshots

With `--screencopy`, run `/usr/bin/grim` from a terminal to capture unlocked physical outputs. Standalone grim excludes independent RD and MCP Viewports. Substitute your output name below. Other applications can also invoke grim with this access.

```bash
grim all.png
grim -o DP-5-Viewport one.png
grim -g "40,60 320x240" crop.png
```

**PrintScreen** (SysRq / Print) launches `grim` to save the active viewport as a PNG. It uses `GRIM_DEFAULT_DIR`, the XDG pictures directory or the working directory, in that order. Only the instance of grim launched by Axial gets the private Wayland connection. `run.sh` adds `--screencopy` if grim or the wlr backend is installed. Include this flag when starting the binary directly.

To open Spectacle after capture, merge these settings into your existing `config.yaml`. Spectacle runs under Xwayland and reads the PNG from `grim` on standard input. Save or copy the image in the editor. Set `screenshot_editor: []` to restore automatic saving.

```yaml
xwayland: true
shortcuts:
  screenshot_editor: [env, QT_QPA_PLATFORM=xcb, spectacle, --new-instance, --edit-existing, /dev/stdin]
```

## Troubleshooting

If video freezes, start with `AXIAL_CAPTURE_TRACE=1 ./run.sh DP-5 60 2>capture.log`. Look for repeated `screencopy request` and `screencopy ready` messages, viewport IDs and advancing timestamps. The log contains no images.

If the chooser does not appear, run this in an Axial terminal. A value of `1` indicates monitors, `2` indicates windows and `u 3` indicates both.

```sh
busctl --address="$DBUS_SESSION_BUS_ADDRESS" get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes
```

## Screen locking

Launch an `ext-session-lock-v1` client from inside Axial. The lock covers physical displays and their input. Sharing a physical viewport ends when the screen locks. Select it again after unlocking.

**Remote sessions and streams on independent viewports, as well as individual window streams, continue while locked.** Changes made remotely affect the same workspace. Stop any unwanted streams or servers before locking. The lock client authenticates the user. If it crashes, the session stays locked. Save your work and use a test session for the first trial.

Configure automatic locking in the shell or an external idle client. `ext-idle-notify-v1` reports idle state per seat. When an application requesting `idle-inhibit` becomes completely hidden, its inhibition ends. Input-only notifications and manual locking are unaffected.
