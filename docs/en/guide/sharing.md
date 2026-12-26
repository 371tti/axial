# Screen sharing and screenshots

[日本語](../../jp/guide/sharing.md) · [User guide](../guide.md)

## Share a screen in Discord

1. Install these packages on Arch Linux or CachyOS.

   ```sh
   sudo pacman -S --needed xdg-desktop-portal-wlr xdg-desktop-portal-gtk pipewire wireplumber zenity grim
   ```

2. Log back into **Axial** from the login screen to enable sharing. Run PipeWire and WirePlumber as the same user.
3. Quit Discord in other sessions and run `discord --ozone-platform=wayland` in an Axial terminal.
4. Choose **Entire Screen** in Discord and select **one viewport**. Physical displays have names such as `DP-5-Viewport` or `HDMI-A-1-Viewport`.

The stream follows the selected camera. Portals that offer individual windows capture the window and its subsurfaces without showing other windows in front. Discord does not require the local socket option `--capture`.

<details>
<summary>Testing from a source checkout</summary>

Run `AXIAL_PORTAL=1 ./run.sh DP-5 60` from another TTY. Substitute your connector and refresh rate. `run.sh` loads the [portal settings](../../../session/xdg-desktop-portal/axial-portals.conf) and [viewport chooser](../../../session/xdg-desktop-portal-wlr.ini) on a private D-Bus. `AXIAL_PORTAL=1` fails if the wlr backend is missing. Set it to `0` to disable the private bus.

Adding `--agent alice` makes `Axial-view-alice` available for sharing. The primary headless output is `Axial-1`. See [how capture works](../outputs.md#capture-and-headless).

</details>

## Screenshots

**PrintScreen** (SysRq / Print) launches `grim` to save the active viewport as a PNG. It uses `GRIM_DEFAULT_DIR`, the XDG pictures directory or the working directory, in that order. Only the instance of grim launched by Axial gets the private Wayland connection. Both `axial-session` and `run.sh` add `--screencopy` if grim or the wlr backend is installed. Include this flag when starting the binary directly.

With `--screencopy`, run `/usr/bin/grim` from a terminal to capture unlocked physical outputs. Standalone grim excludes independent RD and MCP Viewports. Substitute your output name below. Other applications can also invoke grim with this access.

```bash
grim all.png
grim -o DP-5-Viewport one.png
grim -g "40,60 320x240" crop.png
```

To open Spectacle after capture, merge these settings into your existing `config.yaml`. Spectacle runs under Xwayland and reads the PNG from `grim` on standard input. Save or copy the image in the editor. Set `screenshot_editor: []` to restore automatic saving.

```yaml
xwayland: true
shortcuts:
  screenshot_editor: [env, QT_QPA_PLATFORM=xcb, spectacle, --new-instance, --edit-existing, /dev/stdin]
```

### Select and edit a region with Flameshot

Install `flameshot`, `grim` and `xdg-desktop-portal-wlr`, log back into Axial and run `flameshot gui`. Flameshot captures the screen through the Screenshot portal. Apps that ask the portal to select a region also need `slurp`.

To launch Flameshot with PrintScreen, merge these bindings into your existing `shortcuts.commands`. Flameshot takes its own screenshot, so leave `screenshot_editor` unchanged.

```yaml
shortcuts:
  commands:
    SysRq: [flameshot, gui]
    Print: [flameshot, gui]
```

## Troubleshooting

If video freezes, log out and run `AXIAL_CAPTURE_TRACE=1 axial-session 2>capture.log` from a TTY. Look for repeated `screencopy request` and `screencopy ready` messages, viewport IDs and advancing timestamps. The log contains no images.

If the chooser does not appear, run this in an Axial terminal. A value of `1` indicates monitors, `2` indicates windows and `u 3` indicates both.

```sh
busctl --address="$DBUS_SESSION_BUS_ADDRESS" get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.ScreenCast AvailableSourceTypes
```

## Screen locking

Launch an `ext-session-lock-v1` client from inside Axial. The lock covers physical displays and their input. Sharing a physical viewport ends when the screen locks. Select it again after unlocking.

**Remote sessions and streams on independent viewports, as well as individual window streams, continue while locked.** Changes made remotely affect the same workspace. Stop any unwanted streams or servers before locking. The lock client authenticates the user. If it crashes, the session stays locked. Save your work and use a test session for the first trial.

Configure automatic locking in the shell or an external idle client. `ext-idle-notify-v1` reports idle state per seat. When an application requesting `idle-inhibit` becomes completely hidden, its inhibition ends. Input-only notifications and manual locking are unaffected.
