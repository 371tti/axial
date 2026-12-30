# Installation and first login

[Contents](../index.md)

Use Arch Linux or CachyOS on x86_64 with a Vulkan 1.3 GPU and driver, and a login manager that offers Wayland sessions. Release binaries require x86-64-v3. Simultaneous output across GPUs still needs hardware testing.

## Installation methods

For any installation method, run `sudo pacman -S --needed alacritty` to install the terminal used by the default **Super + Enter** shortcut.

| Build | Installation |
|---|---|
| Release | Download `install.sh` from [release assets](https://github.com/371tti/axial/releases/latest) and run the commands below in that directory |
| AUR | `paru -S axial-git`. Set up [DMS and X11](../integrations/desktop.md) and [register MCP](../integrations/mcp.md) separately |
| Local source | [Get the source](../development/contributing.md) and run the commands below from the repository root |

## Release and source installers

```sh
bash ./install.sh --dry-run
bash ./install.sh
```

Run the script as a regular user. The release installer looks for the matching package beside the script, downloads it if missing, verifies its SHA-256 and asks for confirmation through pacman.

- **1** installs [DMS](../integrations/desktop.md) for its panel and launcher, plus grim for screenshots. The DMS preset allows DMS to manage windows and read and write the clipboard. **Enter** installs Axial alone. A bare background is normal without a panel.
- If prompted to use the DMS preset, press **Enter** to keep your settings and configure DMS manually, or `y` to back up and replace your settings. New configurations enable Xwayland unless you pass `--no-xwayland`.
- [MCP](../integrations/mcp.md) registration is optional. Allowing input also grants control over existing windows. Press **Enter** to skip.

## First login and basic controls

1. Choose **Axial** at login. Press **Super + Enter** to open a terminal. Super usually carries a Windows logo.
2. Hold **Super** and move the mouse without pressing a button. The pale frame marks the next view. Release to return to 1:1 there.
3. Use **Super + Ctrl + Alt + Arrow** to select the next window. The camera follows if it is offscreen. Lost the terminal? Press **Super + M**, type `alac`, then **Tab** and **Enter** to go to it.
4. Press **Super + /**, type `settings` and press **Enter** to open [Settings](../configuration/settings.md). The default keyboard layout is Japanese.

[Move the camera and manage windows (47 s)](../../assets/axial-controls.mp4)

[Step-by-step controls](../controls/windows.md) · [RD before login](../integrations/greeter.md)

## Update or remove

Save your work and press **Ctrl + Alt + Esc** on the local keyboard to end the session.

- Run the new installer and sign in again. From a checkout, use `git pull --ff-only` then `./install.sh`. Keep both ends of RD on the [same protocol](../api/rd.md).
- `bash ./install.sh uninstall` removes Axial and its login entry. Personal settings, DMS and Xwayland remain. Automatic MCP registration is removed only if unchanged.
