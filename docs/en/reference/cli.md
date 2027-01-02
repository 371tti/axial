# CLI, environment and files

[Contents](../index.md)

`axial [OPTIONS] [-- COMMAND ARGS…]` ends the session when the optional client exits. These commands leave the physical display alone.

```sh
axial --list-gpus
axial --check-config --config ./config.yaml
axial --headless 1280x720 --hz 60 --duration 10
```

`axial report [-o FILE]` displays [diagnostics for a bug report](../troubleshooting/problems.md#attach-diagnostics-to-an-issue). Use `-o` or `--output` to save a new file.

## Options

| Option | Effect |
|---|---|
| `--config FILE` / `--print-config` | Use this file / print annotated defaults and exit |
| `--mod KEY` / `--grid WxH` | Override `AXIAL_MOD` / `AXIAL_GRID`. Environment overrides YAML |
| `--probe DEVICE` | Test framebuffer allocation on a DRM card without modesetting |
| `--output NAME` / `--hz N` | Connector and Hz, e.g. `--output card1-DP-1 --hz 165` |
| `--secondary NAME HZ X Y` | Add a display at a [World](../concepts/world.md) origin. Repeatable. CLI layout replaces the saved selection |
| `--gpu NODE` | Require this DRM card or render node for rendering |
| `--headless WxH` | Virtual display, 60 Hz by default, no TTY required |
| `--capture` / `--no-capture` | Enable / disable local [capture sockets](../api/control.md) |
| `--screencopy` | Enable Wayland capture for grim and the portal |
| `--agent NAME` | Add a named seat and Viewport. Repeatable. External input to seat0 requires headless mode |
| `--stats` / `--stats-csv FILE` | [Stats](../development/performance.md) overlay / record to a new CSV file |
| `--duration N` | Exit after a positive integer number of seconds |

## Locate files

Settings live in `$XDG_CONFIG_HOME/axial/` (usually `~/.config/axial/`), sockets in `$XDG_RUNTIME_DIR` and packaged examples in `/usr/share/doc/axial/examples/`.

| File or service | Open or check |
|---|---|
| [config.yaml](../../../config.yaml) | `axial settings` / `axial --check-config`. About is `axial info` |
| [wmc.yaml](../../../wmc.yaml) | `axial wmc --check-config`. Open the palette with [Mod + /](../controls/wmc.md) |
| [rd.yaml](../../../rd.yaml) | `axial-rd-server --check-config`. Connect using [axial-rd-client](../integrations/rd.md) |
| [greetd](../integrations/greeter.md) | `axial greeter --help`. Separate login session |
| [MCP](../integrations/mcp.md) | `axial-mcp --help`. The host owns stdio |

The [session launcher](../../../packaging/aur/axial-git/axial-session) starts a private D-Bus session and sets `XDG_CURRENT_DESKTOP=Axial` and `XDG_SESSION_TYPE=wayland`.
