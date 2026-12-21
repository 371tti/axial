# Getting started with Axial

[日本語](../jp/guide.md) · [Controls](guide/controls.md) · [Settings](guide/settings.md)

Axial is a Wayland compositor for Linux. Arrange windows on a large desktop and move the camera to see different parts of it. The area you see on screen is your **viewport**.

[Installation](#installation) · [First login](#first-login) · [What you can do](#what-you-can-do)

## Installation

> [!WARNING]
> **GPU compatibility in v0.2.0**
>
> - Axial works on our **NVIDIA** development system (GeForce RTX 4070 SUPER).
> - We haven't verified physical display output with **Mesa Vulkan drivers** on hardware yet. We plan to test and support these configurations.
> - We plan to support **simultaneous output across multiple GPUs**. For now, all active displays must use the same GPU (one DRM card). For example, if separate GPUs drive a laptop's built-in panel and external monitor, you can only use one at a time.

You need a GPU and driver with Vulkan 1.3 support and a login screen that lets you select a Wayland session.

On Arch Linux and CachyOS (x86_64), both installers use `pacman` to install the same `axial` package. It places `axial`, `axial-session`, `axial-rd-server`, `axial-rd-client` and `axial-mcp` in `/usr/bin/`. You can move or remove the repository after installation.

Preview changes with `bash ./install.sh --dry-run`. If the installer detects the old login entry pointing to `/usr/local/bin/axial-session`, run `bash ./install.sh uninstall` first. Your personal settings are preserved.

Both installers include `xwayland-satellite` by default and enable X11 apps in new configurations. For a Wayland-only setup, run `bash ./install.sh --no-xwayland`. If you keep an existing configuration, check your [X11 settings](guide/settings.md#run-x11-applications).

### Prebuilt package (Arch Linux / CachyOS, x86_64)

Download `install.sh` from **Assets** on the [Releases page](https://github.com/371tti/axial/releases). Run it as a regular user in the download directory.

```bash
sudo pacman -S --needed alacritty
bash ./install.sh
```

The script downloads the matching package, checks its SHA-256 digest and installs it with `pacman`. It uses the matching `.pkg.tar.zst` if present in the same directory. Run the new release’s installer to update. Use `bash ./install.sh uninstall` to uninstall.

### Build from source

Run the installer as a regular user. It uses `makepkg` to build the package from your local source. Review the prompts from `pacman` to install missing dependencies and the finished package.

```bash
sudo pacman -S --needed git base-devel python alacritty
git clone https://github.com/371tti/axial.git
cd axial
./install.sh
```

### Choose a desktop

Both options write a complete configuration to `$XDG_CONFIG_HOME/axial/config.yaml` (usually `~/.config/axial/config.yaml`) on a fresh installation. Settings that require a path or listen address are shown as commented examples.

- **1 — Axial + DMS** installs a panel, launcher, clipboard history and screenshot tool. DMS gets permission to manage windows and access your clipboard.
- **2 — Axial only** is the default when you press Enter. It keeps existing settings. A fresh installation starts without a panel.

If you already have a `config.yaml`, selecting 1 prompts you before replacing it. Press Enter to keep it or type `y` to save a numbered backup such as `config.yaml.~1~` and apply the [DMS preset](guide/settings.md#dux-modular-shell-dms-example).

If prompted to register Axial with ChatGPT or Codex, press **Enter** to skip. Registering lets the AI view and control existing windows.

## First login

1. Log out and select **Axial** on the login screen. With DMS configured, press **Super + Space** for the launcher or **Super + V** for clipboard history.
2. Press **Super + Enter** to open Alacritty. Super is usually the Windows logo key.
3. Hold **Super** and move the mouse without pressing a button. Release Super to fill the screen with the area inside the light blue frame.
4. If you lose sight of the terminal, press **Super + M** → type `alac` → **Tab** → **Enter** to return to it.
5. Press **Super + /** to open the command palette, type `settings` and press **Enter** to open [Settings](guide/settings.md#settings-window).

**Log out** by saving your work and pressing **Ctrl + Alt + Esc** on the local keyboard. Use this shortcut if [logging out through DMS leaves a blank screen](guide/workarounds.md#logout).

## What you can do

The default keyboard layout is Japanese. To change it, select **Keyboard** in Settings.

| Task | Guide |
|---|---|
| Move, resize and arrange windows | [Illustrated controls](guide/controls.md) · [Find windows by name](guide/controls.md#wmc) |
| Add a panel or launcher | [DMS and clipboard history](guide/settings.md#launching-the-shell-and-applications) |
| Change colors and motion | [Settings window](guide/settings.md#settings-window) · [Animation](guide/settings.md#animation) · [Configuration files](guide/settings.md#choosing-a-configuration-file) |
| Set up input and displays | [Keyboard layout and IME](guide/settings.md#keyboard-and-japanese-input) · [Multiple monitors and rotation](guide/settings.md#multiple-physical-outputs) |
| Capture or share your screen | [PrintScreen and screen sharing](guide/sharing.md) |
| Control Axial from another device or an AI agent | [Remote desktop](guide/remote-desktop.md) · [MCP](guide/viewport.md#axial-mcp) |

<details>
<summary>Try, update or uninstall the source build</summary>

- **Try it** by logging in on a separate virtual terminal (TTY) and running `./run.sh` from the repository. Closing the initial Alacritty window ends the session.
- **Update** by running `git pull --ff-only` followed by `./install.sh` in the repository, then log in again.
- **Uninstall** with `bash ./install.sh uninstall` from either installer. This removes the package and login entry, plus any unchanged MCP registration created by the installer.

</details>
