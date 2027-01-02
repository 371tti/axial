# Axial documentation

[Install](getting-started/install.md) → [Window controls](controls/windows.md) → [Settings](configuration/settings.md)

[Troubleshoot](troubleshooting/problems.md) · [Report a bug and collect diagnostics](troubleshooting/report.md)

Hold **Mod** (**Super** by default) and move the mouse to pan across the desktop. **Mod + Ctrl + Alt + Arrow** focuses the next window. If it is offscreen, the camera follows. Use [Mod + M](controls/wmc.md) to search by name.

[Pan, swap, focus and restore a layout from WMC history (43 s)](../assets/axial-demo.mp4)

The last part of the video shows how to arrange three windows with [WMC](controls/wmc.md), move elsewhere and press **Mod + /** → **↑** → **Enter** to bring back the same layout.

## Concepts and controls

- [World, viewports and seats](concepts/world.md)
- [Camera and window controls](controls/windows.md) · [Window swapping](controls/swap.md) · [Window search and layout with WMC](controls/wmc.md)

## Configuration

[Settings and YAML](configuration/settings.md) · [Appearance, motion and placement](configuration/appearance.md) · [Keys and devices](configuration/input.md) · [Displays, GPU and timing](configuration/displays.md) · [Apps and services](configuration/programs.md) · [Shaders](configuration/shaders.md)

## Integrations

[DMS, IME and X11](integrations/desktop.md) · [Sharing and locking](integrations/sharing.md) · [Remote desktop](integrations/rd.md) · [Login screen](integrations/greeter.md) · [MCP setup and permissions](integrations/mcp.md)

## Reference

[Default keys](reference/keys.md) · [WMC syntax](reference/wmc.md) · [Settings reference](reference/config.md) · [CLI, environment and files](reference/cli.md)

## External APIs

[Choose an interface](api/overview.md) · [Control](api/control.md) · [MCP](api/mcp.md) · [Shader](api/shader.md) · [Wayland versions and access](api/wayland.md) · [Support matrix](api/protocols.md) · [RD](api/rd.md)

## Development

[Code map](development/map.md) → [Design principles](development/principles.md) → [Architecture](development/architecture.md)

- **Input and window management** · [WM and coordinates](development/wm.md) · [Wayland](development/wayland.md) · [Xwayland](development/xwayland.md)
- **Rendering** · [Buffers](development/buffers.md) → [Scheduling](development/frames.md) → [Damage and composition](development/rendering.md) → [Outputs and capture](development/outputs.md) · [NVIDIA workaround](development/nvidia.md)
- **Workflow** · [Build and release](development/contributing.md) · [Tests](development/testing.md) · [Statistics and benchmarks](development/performance.md)
