# Getting started with Axial

[日本語](../jp/guide.md) · [Docs](../README.md) · [Controls](guide/controls.md) · [Settings](guide/settings.md)

Axial is a Wayland compositor for Linux. Arrange windows on a large desktop and move the camera to see different parts of it. The area you see on screen is your **viewport**.

[Installation](#installation) · [First login](#first-login) · [Update or uninstall](#update-or-uninstall) · [Build from source](#build-from-source)

## Installation

The installers support Arch Linux and CachyOS on x86_64. You need a GPU and driver with Vulkan 1.3 support and a login screen that lets you select a Wayland session.

> [!NOTE]
> Multi-GPU configurations have not yet been tested on hardware.

If Ananicy-CPP is running, installing the package reloads its priority rules. On CachyOS, `axial` and `axial-session` use the same `LowLatency_RT` profile as niri. Ananicy-CPP is optional. The installer does not enable the service.

### Prebuilt package (Arch Linux / CachyOS, x86_64)

Download **`install.sh`** from **Assets** on the [latest release](https://github.com/371tti/axial/releases/latest). Run these commands as a regular user in the download directory. These commands also install Alacritty for the default **Super + Enter** shortcut.

```bash
sudo pacman -S --needed alacritty
bash ./install.sh
```

The script downloads the matching package, verifies its SHA-256 digest and installs it with `pacman`. It uses a matching `.pkg.tar.zst` in the same directory if one is present.

### Choose a desktop

| Choice | First login |
|---|---|
| **1** · Axial + Dux Modular Shell (DMS) | Includes a panel, launcher, clipboard history and screenshots. DMS gets permission to manage windows and access the clipboard. |
| **2** or **Enter** · Axial only | Starts without a panel on a fresh install. Keeps existing settings if present. |

A fresh install creates [`~/.config/axial/config.yaml`](guide/settings.md#choosing-a-configuration-file). If prompted to replace an existing configuration with the [DMS preset](guide/settings.md#dux-modular-shell-dms-example), press **Enter** to keep it or **y** to make a numbered backup and replace it.

Press **Enter** to skip registration with ChatGPT or Codex. If you allow registration, an AI can view and control existing windows through [MCP](guide/viewport.md#axial-mcp).

<details>
<summary>Installer options and file locations</summary>

- Preview changes with `bash ./install.sh --dry-run`. Pass `--dms` to select DMS without the desktop prompt.
- Both installers include `xorg-xwayland` and enable X11 apps in new configurations by default. Pass `--no-xwayland` for a Wayland-only setup. Check [X11 settings](guide/settings.md#run-x11-applications) if you keep an existing configuration.
- Both install `axial`, `axial-session`, `axial-rd-server`, `axial-rd-client` and `axial-mcp` in `/usr/bin/`. You can move or remove the downloaded files or repository after installation.
- If the installer detects a legacy login entry pointing to `/usr/local/bin/axial-session`, run `bash ./install.sh uninstall` first.

</details>

## First login

1. Log out and select **Axial** on the login screen. With DMS configured, press **Super + Space** for the launcher or **Super + V** for clipboard history.
2. Press **Super + Enter** to open Alacritty. Super is usually the Windows logo key.
3. Hold **Super** and move the mouse without pressing a button. Release Super to fill the screen with the area inside the frame.
4. If you lose sight of the terminal, press **Super + M** → type `alac` → **Tab** → **Enter** to return to it.
5. Press **Super + /** to open the command palette, type `settings` and press **Enter** to open [Settings](guide/settings.md#settings-window).

For display and RD access before login, set up [greetd and DMS Greeter](guide/greeter.md) separately.

**Log out** by saving your work and pressing **Ctrl + Alt + Esc** on the local keyboard. Use this shortcut if [logging out through DMS leaves a blank screen](guide/workarounds.md#logout).

## What you can do

The default keyboard layout is Japanese. To change it, select **Keyboard** in Settings.

| Task | Guide |
|---|---|
| Move, resize and arrange windows | [Illustrated controls](guide/controls.md) · [Find windows by name](guide/controls.md#wmc) |
| Add a panel or launcher | [DMS and clipboard history](guide/settings.md#launching-the-shell-and-applications) |
| Change colors and motion | [Settings window](guide/settings.md#settings-window) · [Animation](guide/settings.md#animation) · [Configuration files](guide/settings.md#choosing-a-configuration-file) |
| Set up input and displays | [Keyboard layout and IME](guide/settings.md#keyboard-and-japanese-input) · [Multiple monitors and rotation](guide/settings.md#multiple-physical-outputs) |
| Share a keyboard between two mice | [Assign devices and switch seats](guide/settings.md#physical-input-seats) |
| Capture or share your screen | [PrintScreen and screen sharing](guide/sharing.md) |
| Control Axial from another device or an AI agent | [Remote desktop](guide/remote-desktop.md) · [MCP](guide/viewport.md#axial-mcp) |

## Update or uninstall

- **Release builds** — Download [the new release’s `install.sh`](https://github.com/371tti/axial/releases/latest) and run `bash ./install.sh` in the download directory. You can update in place.
- **Source builds** — Run `git pull --ff-only` followed by `./install.sh` in the repository.
- **After updating** — Wait for installation to finish, then log out and back in.
- **Uninstall** — Run `bash ./install.sh uninstall` with either installer to remove the package and login entry. Personal settings, DMS and Xwayland stay installed. The installer removes its MCP registration only if you have left it unchanged.

## Build from source

Run the installer as a regular user. It uses `makepkg` to build the package from your local source. Review the prompts from `pacman` to install missing dependencies and the finished package.

```bash
sudo pacman -S --needed git base-devel python alacritty
git clone https://github.com/371tti/axial.git
cd axial
./install.sh
```

[Choose a desktop](#choose-a-desktop) as you would for the prebuilt package. To try Axial without installing it, log in on a separate virtual terminal (TTY) and run `./run.sh` from the repository. Closing the initial Alacritty window ends the session.
