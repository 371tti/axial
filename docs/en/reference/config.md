# Configuration keys

[日本語](../../jp/reference/config.md) · [Contents](../index.md)

[Saving and checking settings](../configuration/settings.md) · [config.yaml](../../../config.yaml) · [wmc.yaml](#wmcyaml) · [rd.yaml](#rdyaml)

[Apps](#session-and-applications) · [Connections](#capture-and-connections) · [Displays](#outputs) · [Scheduling](#client_sync) · [Appearance and placement](#animation) · [Input](#keyboard) · [Bindings](#shortcuts)

Dots denote nesting in `config.yaml`. `[]` denotes each list element. Omitted fields use built-in defaults. The installer can write explicit overrides. Unknown fields cause an error. Add entries to existing sections without repeating a key.

- **Save** means after saving the active file and finishing input on all seats. **Start** means the next Axial session.
- Ranges are inclusive. `u32` is an integer from 0 to 4,294,967,295. `i32` and `i64` are signed 32- and 64-bit integers. `usize` is an unsigned pointer-sized integer. RGB is three sRGB numbers, each from 0 to 1.
- A command is an array of strings starting with a nonblank executable name. NUL is forbidden throughout. Fields accepting `[]` specify its meaning.

## Session and applications

| Key | Default | Type and constraints | Applies |
|---|---|---|---|
| `terminal` | `[konsole, --separate]` | Command for `shortcuts.terminal` | Save |
| `shell` | `[]` | Command, empty to skip launch | Start |
| `shell_helpers` | `[]` | Absolute executable paths for direct children. Requires `shell` | Start |
| `clipboard_helpers` | `[]` | Absolute executable paths granting selection access even when launched separately | Start |
| `single_seat_apps` | `[]` | Absolute executable paths for primary-seat-only clients | New connections after save |
| `xwayland` | `false` | Boolean enabling X11 | Start |
| `ime` | `fcitx5` | `fcitx5` / `ibus` / `inherit` (keep environment) | Start |
| `decorations` | `none` | `none` / `client` (app title bars) | Start |

Validation checks file existence and executable bits for all three executable lists. See [launch and permissions](../configuration/programs.md) and [desktop integration](../integrations/desktop.md).

## Capture and connections

| Key | Default | Type and constraints | Applies |
|---|---|---|---|
| `capture` | `true` | Boolean for same-user capture sockets | Start |
| `mcp` | `true` | Boolean. Unavailable without capture | Save with capture enabled at start |
| `rd_server` | `null` | IPv4 / IPv6 address string or `null` (no autostart). Address requires `capture: true` | Save with capture enabled at start |
| `mcp_defaults.cursor_duration_ms` | `0` | Integer 0–1000 ms, 0 moves instantly | `axial-mcp` launch |
| `mcp_defaults.idle_timeout_secs` | `300` | Positive `u32` seconds | `axial-mcp` launch |

## outputs

[Physical layout](../configuration/displays.md) is saved separately. The first `outputs` entry is primary.

| Key | Default | Type and constraints | Applies |
|---|---|---|---|
| `gpu` | `null` | Absolute DRM node path or `null` (automatic) | Start |
| `outputs` | `[]` | Array of outputs, empty for automatic detection | Start |
| `outputs[].connector` | Required | Unique nonempty connector name without whitespace | Start |
| `outputs[].hz` | `null` | Positive `u32` Hz or `null` (automatic) | Start |
| `outputs[].origin` | `null` | `[i64, i64]` bottom left in World logical px. `null` starts primary at `[0, 0]` and adds others to the right | Start |
| `outputs[].sync` | `true` | Boolean. `false` uses spare time on demand | Save¹ |
| `outputs[].sync_priority` | `0` | `i32`. Higher values reserve time first | Save¹ |
| `outputs[].sync_period_us` | `null` | Positive `u32` µs. `null` or shorter than the mode period uses that period | Save¹ |
| `rotations` | `{}` | Connector → clockwise integer degrees `0` / `90` / `180` / `270`. Defaults to 0 without a saved layout | Start |
| `subpixel` | `{}` | Connector → `rgb` / `bgr` / `vrgb` / `vbgr` / `none`. Omit to use DRM | Start |

¹ Only matching connectors selected through YAML at startup receive updates. Automatic detection, CLI layouts and headless sessions ignore per-output settings.

## client_sync

All apply on save. App rules affect frame callbacks only.

| Key | Default | Type and constraints |
|---|---|---|
| `client_scheduling` | `immediate` | `immediate` / `spread` / `batch` / `hybrid`. Last three scheduled for removal |
| `frame_margin_us` | `100` | Positive `u32` µs of fixed margin per estimate |
| `client_sync` | `{}` | Nonblank Wayland app ID or X11 class → rule. Exact match |
| `client_sync.<id>.sync` | `true` | Boolean. With `false`, callback requests alone do not drive updates |
| `client_sync.<id>.sync_period_us` | `null` | Positive `u32` µs or `null` (no limit). Minimum per-Surface callback interval while synchronized |

## animation

For [appearance and placement](../configuration/appearance.md), `grid` applies at startup and all other fields on save.

| Key | Default | Type and constraints |
|---|---|---|
| `grid` | `[120, 135]` | Width and height, each an integer from 1 to 2,147,483,647 logical px |
| `initial_size` | `[50vw, 100vh]` | New width and height. Each a `u32` in cells, a `u32` with `px` / `vw` / `vh`, or `full` |
| `initial_position` | `cascade` | `center` / `cascade` / `avoid` on launch and restore |
| `theme` | `fixed` | `fixed` / `relative` (Desktop) |
| `accent` | `null` | RGB or `null` (built-in colors) in the fixed theme |
| `unfocused_border_color` | `[0.32, 0.35, 0.40]` | RGB or `null` (hide unfocused border) |
| `window_corner_radius` | `10` | Integer 0–255 screen px, 0 for square corners |
| `animation.duration_ms` | `150` | Integer 0–2000 ms, 0 for instant changes |
| `animation.easing` | `[0.25, 1, 0.5, 1]` | Cubic Bézier `[x1, y1, x2, y2]`. Numbers with x in [0, 1] and finite y |
| `animation.mod_zoom` | `0.90` | Scale while holding Mod, number from 0.05 to 1 |
| `animation.grid_opacity` | `0.06` | Opacity, number from 0 to 1. Zero hides the grid |
| `thumbnail_fps` | `null` | Integer 0–255 callbacks/s or `null` (normal). Zero defers callbacks outside 1:1 frames |
| `shaders.window_border`, `shaders.viewport_border`, `shaders.grid` | `null` | Each a Slang path or `null` (built-in). Relative to `config.yaml` |

## keyboard

[Input settings](../configuration/input.md) apply on save except for `preallocated_seats`.

| Key | Default | Type and constraints |
|---|---|---|
| `keyboard.layout` | `jp` | XKB layout string, comma-separated for multiple layouts |
| `keyboard.model` | `jp106` | XKB model string |
| `keyboard.variant` | `""` | XKB variant string aligned with the layouts |
| `keyboard.options` | `""` | XKB options string |
| `keyboard.repeat_delay_ms` | `600` | Nonnegative `i32` ms |
| `keyboard.repeat_rate` | `25` | Nonnegative `i32` repeats/s, 0 disables |
| `physical_seats` | `[{name: seat0}]` | Nonempty array, primary first. Waits for restart if slots run out |
| `physical_seats[].name` | Required | Unique string of 1–32 ASCII letters, digits, `-` or `_`. No `reserved-` prefix. Only the first may be `seat0` |
| `physical_seats[].devices` | `[]` | Paths directly under `/dev/input/by-path/` or `/dev/input/by-id/` containing `-event`. Unique per seat |
| `preallocated_seats` | `16` | Spare count at startup, `usize`. Settings accepts 0–255 |

## shortcuts

All fields below belong under `shortcuts` and apply on save. See [controls](keys.md) and [editing bindings](../configuration/input.md).

- Use case-insensitive Linux physical key names with optional `KEY_`, or evdev codes 1–767. A single digit as an ordinary key refers to the number row.
- Join distinct modifiers `Mod` / `Super` / `Ctrl` / `Alt` / `Shift` with `+`. A chord ends in an ordinary key, optionally preceded by modifiers and at most one ordinary prefix key. `Ctrl+Alt+Esc` and `Ctrl+Alt+F1` through `F12` are reserved.

| Key | Default | Type and constraints |
|---|---|---|
| `mod` | `Super` | Both Super keys. Accepts `LeftSuper` / `RightSuper` or another physical key |
| `terminal`, `next_seat` | `Home+Enter` / `Mod+F6` | Chords for terminal launch and seat switching |
| `resize_full`, `minimize`, `restore` | `Mod+F` / `Mod+H` / `Mod+Tab` | Chords for resize, minimize and restore |
| `close`, `force_close` | `Mod+Q` / `Mod+Q` | Close request and hold-to-force chords. Only this pair may share a chord |
| `reset_view` | `Mod+0` | Reset view chord |
| `zoom_in`, `zoom_out` | `Mod+PageUp` / `Mod+PageDown` | Chords including `Mod` |
| `left`, `right`, `up`, `down` | `Left` / `Right` / `Up` / `Down` | One ordinary key per direction |
| `pan`, `pan_boundary` | `Mod` / `Mod+Shift` | Direction modifiers. `pan` also controls mouse motion |
| `carry`, `swap` | `Mod+Ctrl` / `Mod+Ctrl+Shift` | Direction modifiers. `carry` also controls mouse motion |
| `resize`, `resize_boundary` | `Mod+Alt` / `Mod+Alt+Shift` | Direction modifiers. `resize` also controls mouse motion |
| `focus`, `focus_visible` | `Mod+Ctrl+Alt` / `Mod+Ctrl+Alt+Shift` | Direction modifiers |
| `carry_resize`, `zoom` | `Mod+Ctrl+Alt` / `Mod` | Mouse motion and wheel modifiers |
| `commands` | `{Mod+Enter: [alacritty]}` | Chord or `BTN_*` → command, media action or `null` (unbind default) |
| `screenshot_editor` | `[]` | Command reading PNG on stdin, empty to save directly |
| `wmc` | `{Mod+M: "move ", Mod+C: "call ", Mod+Slash: ""}` | Chord → initial string without control characters. Trailing spaces preserved |
| `global` | `[]` | Array of app grants |

Specifying `commands` or `wmc` replaces that entire map. Media actions are `volume_up`, `volume_down`, `mute`, `mic_mute`, `play_pause`, `play`, `pause`, `stop`, `previous` and `next`.

All five `global[]` fields are required. `app` and `id` are nonblank strings forming a unique pair. `description` is a string. All three exclude control characters. `trigger` is a chord without a prefix key. `seats` is a nonempty list of names, using `virtual:writer` for a virtual seat. Duplicate bindings on one seat or conflicts with Axial are errors.

## wmc.yaml

[WMC](../controls/wmc.md) reads this file on each launch. Name labels also update their font and accent on Axial startup and reload.

| Key | Default | Type and constraints |
|---|---|---|
| `font` | `UDEV Gothic NFLG` | Nonblank string without control characters |
| `history_limit` | `100` | `usize` entries, 0 for no history |
| `preview` | `true` | Boolean for preview |
| `completion` | `true` | Boolean for completion |
| `palette_file` | `null` | Palette path relative to `wmc.yaml`, absolute path or `null` |
| `background`, `text`, `accent`, `selection` | `null` | Each RGB or `null`. Palette files accept only these four fields |
| `keys` | [Per-action defaults](../../../wmc.yaml) | Action → XKB key name without `XK_`. Optional `Ctrl` and `Shift`. Overrides individual defaults. No duplicate chords |

Color precedence is direct override, palette file, desktop palette, then built-in color. In table order the built-in colors are `[0.047, 0.063, 0.094]`, `[0.95, 0.97, 1]`, `[0.43, 0.84, 0.98]` and `[0.18, 0.35, 0.62]`.

## rd.yaml

The [RD server](../integrations/rd.md) reads this file at startup. Each connection overrides only the video fields specified by its client.

| Key | Default | Type and constraints |
|---|---|---|
| `port` | `4433` | UDP port, integer 1–65535 |
| `stats` | `false` | Boolean for stream and transport statistics |
| `fps` | `30` | Integer 1–240 frames/s |
| `bitrate` | `5000000` | Integer 500000–500000000 bit/s |
| `max_q_index` | `200` | AV1 quantizer ceiling, integer 1–220 |
