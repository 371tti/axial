# Getting started with Axial

[日本語](../jp/guide.md) · [Controls](guide/controls.md) · [Settings](guide/settings.md)

Axial is a Wayland compositor for Linux. Arrange windows on a large desktop and move the camera to see different parts of it. The area you see on screen is your **viewport**.

## Installation

You need a GPU and driver with Vulkan 1.3 support and a login screen that lets you select a Wayland session.

Run `bash ./install.sh --dry-run` with either installer to preview changes. Uninstalling keeps your personal settings.

Both installers ask you to choose a desktop.

Both options create a complete `~/.config/axial/config.yaml` on a fresh installation. Settings that require a path or listen address are shown as commented examples.

- **1 — Axial + DMS** installs a panel, launcher, clipboard history and screenshot tool. DMS gets permission to manage windows and access your clipboard.
- **2 — Axial only** is the default when you press Enter. It keeps existing settings. A fresh installation starts without a panel.

If you already have a `config.yaml`, selecting 1 prompts you before replacing it. Press Enter to keep it or type `y` to save a numbered backup such as `config.yaml.~1~` and apply the [DMS preset](guide/settings.md#dux-modular-shell-dms-example).

### Prebuilt package (Arch Linux / CachyOS, x86_64)

Download `install.sh` from **Assets** on the [Releases page](https://github.com/371tti/axial/releases). Run it as a regular user in the download directory. If switching from a source installation, run `./install.sh uninstall` in the original repository first.

```bash
sudo pacman -S --needed alacritty
bash ./install.sh
```

The script downloads the matching package, checks its SHA-256 digest and installs it with `pacman`. It uses the matching `.pkg.tar.zst` if present in the same directory. Run the new release’s installer to update. Use `bash ./install.sh uninstall` to uninstall.

### Build from source

On Arch Linux or CachyOS, install Rust and Cargo (`sudo pacman -S rust` if needed), then run the following command.

```bash
sudo pacman -S --needed git base-devel shader-slang vulkan-icd-loader vulkan-headers \
  mesa seatd libinput libevdev systemd-libs dbus libxkbcommon cairo wayland alacritty
```

Run the installer as your regular user. Keep the repository in place because the login session starts from this directory.

```bash
git clone https://github.com/371tti/axial.git
cd axial
./install.sh
```

If prompted to register Axial with ChatGPT or Codex, press **Enter** to skip. Registering lets the AI view and control existing windows.

## First login

1. Log out and select **Axial** on the login screen. With DMS configured, press **Super + Space** for the launcher or **Super + V** for clipboard history.
2. Press **Super + Enter** to open Alacritty. Super is usually the Windows logo key.
3. Hold **Super** and move the mouse without pressing a button. Release Super to fill the screen with the area inside the light blue frame.
4. If you lose sight of the terminal, press **Super + M** → type `alac` → **Tab** → **Enter** to return to it.

Save your work before pressing **Ctrl + Alt + Esc** to end the Axial session.

## What you can do

Configure shortcuts and displays in `~/.config/axial/config.yaml` using the [example file](../../config.yaml). The default keyboard layout is Japanese.

| Task | Guide |
|---|---|
| Move, resize and arrange windows | [Illustrated controls](guide/controls.md) · [Find windows by name](guide/controls.md#wmc) |
| Add a panel or launcher | [DMS and clipboard history](guide/settings.md#launching-the-shell-and-applications) |
| Set up input and displays | [Keyboard layout and IME](guide/settings.md#keyboard-and-japanese-input) · [Multiple monitors and rotation](guide/settings.md#multiple-physical-outputs) |
| Capture or share your screen | [PrintScreen and screen sharing](guide/sharing.md) |
| Control Axial from another device or an AI agent | [Remote desktop](guide/remote-desktop.md) · [MCP](guide/viewport.md#axial-mcp) |

<details>
<summary>Try, update or uninstall the source build</summary>

- **Try it** by logging in on a separate virtual terminal (TTY) and running `./run.sh` from the repository. Closing the initial Alacritty window ends the session.
- **Update** by running `git pull --ff-only` followed by `./install.sh` in the repository, then log in again.
- **Uninstall** with `./install.sh uninstall` to remove the login entry, launcher and MCP server.

</details>
