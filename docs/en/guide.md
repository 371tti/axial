# Axial user guide

[日本語](../jp/guide.md) · [Overview](../../README.md) · [Sample configuration](../../config.yaml) · [Architecture](architecture.md) · [Wayland API](wayland-api.md)

Run commands from the repository root. To try Axial alongside your current desktop, start [headless](#try-axial-without-switching-desktops).

| Task | Guide |
|---|---|
| Use the keyboard and mouse | [Controls](guide/controls.md) · [Find and arrange windows](guide/controls.md#wmc) |
| Customize the desktop | [Settings and shortcuts](guide/settings.md) · [Japanese input](guide/settings.md#keyboard-and-japanese-input) · [Dux Modular Shell](guide/settings.md#launching-the-shell-and-applications) |
| Manage displays | [Multiple monitors and rotation](guide/settings.md#multiple-physical-outputs) · [Screen locking](guide/sharing.md#screen-locking) |
| Share a view | [Discord and screenshots](guide/sharing.md) · [Remote desktop](guide/remote-desktop.md) |
| Give an AI host access to a viewport | [Register axial-mcp](guide/viewport.md#axial-mcp) · [Tool specification](axial-mcp.md) |
| Control viewports | [Viewports and seats](guide/viewport.md) · [Control GUI](guide/viewport.md#viewport-control-gui) · [Socket protocol](guide/viewport.md#socket-protocol) |
| Verify a build | [Rendering tests](guide/testing.md) · [TTY tests](guide/testing.md#display-verification-from-a-tty) · [4K banding](guide/testing.md#if-the-4k-display-appears-as-horizontal-bands) |
| Troubleshoot | [Known issues, workarounds and platform behavior](guide/workarounds.md) |

## Build

Install Rust, Slang's `slangc`, a Vulkan 1.3 driver, libgbm with `gbm_bo_create_with_modifiers2`, libseat, libinput, libevdev, libudev, libdbus-1, xkbcommon, Cairo and pkg-config.

```bash
cargo build --locked -p axial -p axial-rd-server -p axial-mcp
target/debug/axial --check-config --config ./config.yaml
```

## Try Axial without switching desktops

This starts an offscreen session for 30 seconds with the sample configuration. Use the [control socket](guide/viewport.md#socket-protocol) to capture frames and send input.

```bash
target/debug/axial --config ./config.yaml --headless 1280x720 --duration 30 --agent seat0
```

## Start from a TTY

Log in on another TTY as a regular user. With Alacritty installed, run `./run.sh`. Hold **Super** and move the mouse to pan. Close the terminal or press **Ctrl + Alt + Esc** to exit.

The script builds Axial and opens Alacritty on the first available DRM card. It chooses the highest refresh rate at the largest pixel count for each connected display, placing them left to right in detection order. Optional positional arguments select the connector, refresh rate and duration in seconds. Omit the duration to run indefinitely.

```bash
./run.sh DP-5 60 30
./run.sh DP-5 60 120 --agent alice
./run.sh --headless 1280x720 --duration 30 --agent seat0 -- alacritty
```

If the first argument is an option, the script forwards the arguments directly. For example, `./run.sh --output DP-5 --hz 60` starts the configured shell without launching Alacritty. Press **Home + Enter** to open a terminal. Set `AXIAL_VALIDATION=1` to enable Vulkan and synchronization validation. Launched applications inherit these settings.

## Log in through a display manager

```bash
./install.sh
```

This builds a release and installs `/usr/share/wayland-sessions/axial.desktop` and `/usr/local/bin/axial-session`. The session selects outputs and modes automatically. To specify them, edit `args` in the launcher. It also installs the [MCP server](guide/viewport.md#axial-mcp) at `/usr/local/bin/axial-mcp`. Run `./install.sh uninstall` to remove the login entry, launcher and MCP server.

If the installer detects ChatGPT Desktop or Codex and finds no existing registration, it asks whether to register the MCP server. Type `y` to allow screen access, shared window listing and placement, camera control, and keyboard and mouse input, or press Enter to skip. Uninstalling removes only the registration created by the installer, provided it has not changed.

The launcher runs a copy in `target/session/`. After a development build, run `./install.sh` again and log back in to use the new version. Reinstalling overwrites local launcher edits.
