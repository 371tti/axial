# Settings and Desktop Environment

[日本語](../../jp/guide/settings.md) · [User Guide](../guide.md)

[Settings window](#settings-window) · [Configuration files](#choosing-a-configuration-file) · [Commands](#commands) · [Reload behavior](#session-settings)

[Physical input seats](#physical-input-seats) · [Keyboard and IME](#keyboard-and-japanese-input) · [DMS](#dux-modular-shell-dms-example) · [X11](#run-x11-applications) · [Displays](#multiple-physical-outputs)

<!-- Keep section IDs stable for links from Axial Settings. See ../../README.md. -->
## Settings window

Press **Super + /**, type `settings` and press **Enter**. If you changed Mod, use that key instead of Super. You can also run `axial settings` or choose **Axial Settings** in the app launcher.

<img src="../../assets/screenshots/settings.png" width="720" alt="Previewing borders and corner radius in Appearance">

Each Wayland session has one Settings window. Run `settings` to return to the current page. Select **Info** or run `axial info` in a terminal for the version and project details. To edit a different file, close the window first and run `axial settings --config FILE`.

Select a section on the left. Use the sliders or type a number. Press **Enter** or leave a field to confirm, or **Esc** to cancel the current edit. A reset arrow appears beside each setting that differs from its built-in default.

Select **Guide** in the upper right to open the relevant section on GitHub. On the **Shaders** page, **Shader guide** opens the [configuration example and Slang function reference](#border-and-grid-shaders).

| Section | Controls |
|---|---|
| [Appearance](#follow-the-shell-colors) | **Fixed** lets you choose the accent and [unfocused border color](#unfocused-border) separately. **Desktop** follows the shell accent. You can also adjust [corner rounding](#window-corners). Use swatches or RGB, HEX, HSV, HSL and OKLCH values. **Copy HEX** copies the color code. |
| [Motion](#animation) | Adjust duration and four curve coordinates. Presets include Default, Linear, Ease in, Ease out, Ease in-out and Overshoot. Click the arrow to play in alternating directions. |
| [Viewport](#initial-window-size) | Set grid cell dimensions, zoom and grid opacity while holding Mod, initial window size and placement, and thumbnail FPS. Sizes use the same units as WMC `resize`. |
| [Keyboard](#keyboard-and-japanese-input) | Choose the IME, layout, model, variant, options, repeat delay and repeats per second. A rate of 0 turns off repeat. |
| [Input seats](#physical-input-seats) | Name seats, reserve spares and choose dedicated or shared devices. |
| [Shortcuts](#shortcuts) | Change Mod and the keys for each action. Enter modifiers for movement and focus, and key names for directions. |
| [Applications](#applications-and-launch-keys) | Choose a terminal and screenshot editor, set [per-app Seat compatibility](#single-seat-apps) and assign launch, media and palette keys. |
| [Session](#session-and-shell) | Choose a desktop shell, manage helper permissions and configure X11 and application title bars. |
| [Remote access](#remote-access) | Manage capture, the RD listen address, MCP pointer timing and idle timeout. |
| [Graphics → Arrange displays](#multiple-physical-outputs) | Position and rotate connected displays. |
| [Graphics → GPU and startup](#multiple-physical-outputs) | Choose the rendering GPU, displays, primary display, refresh rates and initial World positions for the next session. |
| [Graphics → Scheduling](#scheduling) | Adjust frame callbacks, fixed margin, per-display sync and priority, and per-app timing. |
| [Graphics → Shaders](#border-and-grid-shaders) | Choose Slang files for window borders, viewport borders and the grid. Relative paths start in the folder containing `config.yaml`. |

### When changes take effect

| Label in [Graphics](../../assets/screenshots/graphics.png) and Settings | What happens |
|---|---|
| **15-second preview** | Select **Apply** in **Arrange displays** or **Scheduling** to try a change. Select **Keep changes** within 15 seconds to save it. |
| **Applies when Axial restarts** | The change takes effect at the next Axial startup. This includes the GPU, connector selection, refresh rates and initial rotation. |
| **Applies after saving** or no label | Ordinary settings save automatically after a short pause. When editing the active file, release the keys and buttons on all seats to apply live changes. |

Select **Revert** or press **Esc** to end a preview immediately. Axial restores your previous settings if you close Settings or let the 15 seconds run out. Before applying, use **Reset** or leave the page to discard your edits. Direct file edits skip the preview.

<img src="../../assets/screenshots/confirm-settings.png" width="720" alt="Countdown with Revert and Keep changes buttons">

Colors are saved as sRGB components from 0 to 1. Out-of-gamut OKLCH values are clipped to sRGB on save.

**Edit config.yaml** opens the same file in your default application. External edits reload automatically. If they conflict with pending changes, use **Discard edits** to drop the pending changes and load the file.

### Applications and launch keys

In **Applications**, select a row and choose **Apply** to confirm. **Cancel** or **Esc** discards the edit. To delete a binding, open its row and choose **Remove**.

- **Terminal** changes the terminal and its shortcut together. The default **Mod + Enter** binding is separate. Edit it under **Launch and media keys**.
- **Screenshot editor** accepts a command that reads PNG from standard input. Choose **Save directly** for automatic saving. A custom Print Screen binding takes precedence.
- Under **Launch and media keys → Add**, enter a key such as `Mod+E`. With **Launch**, type the start of an executable name for suggestions. Enter arguments as in `foot --title "My terminal"`. Quote arguments that contain spaces or start with `#`. There is no shell expansion. Choose **Media** for volume and playback controls or **Unbind** to disable a media key’s default action.
- Under **Command palette → Add**, choose a shortcut and the initial text. Presets such as **Move** include a trailing space so you can type a target immediately.

## Choosing a configuration file

Use `$XDG_CONFIG_HOME/axial/`, or `~/.config/axial/` if the variable is unset or relative. Create only the files you need. Omitted fields use defaults.

| File | Settings | Read at |
|---|---|---|
| [config.yaml](../../../config.yaml) | Outputs, input, Seats, Shell, capture, RD, MCP, WM controls and drawing | Session startup, with selected settings reloaded on save |
| [wmc.yaml](../../../wmc.yaml) | Panel keys and history, shared font and colors for the panel and labels | Each panel launch. Labels update at session startup and on reload |
| [rd.yaml](../../../rd.yaml) | RD server port, statistics and video defaults | RD server startup |

- Mod and grid use CLI options first, then `AXIAL_MOD` / `AXIAL_GRID`, then YAML, then defaults. Capture flags override YAML too.
- Viewport name tabs and cursor name tags share the panel’s `font`. The outline, tab and other seats’ standard cursors take their colors from `accent`. Saving `wmc.yaml` in the default configuration directory updates existing viewports. If you edit only the palette file, use `kill -HUP <PID>` to reload Axial.
- WMC takes each color from local settings, then `palette_file`, then the desktop palette, then defaults. A palette accepts only `background`, `text`, `accent` and `selection`. Relative paths for palettes and shaders start at the directory of the referring YAML file.
- RD client video overrides apply only to the current connection. Credentials and keys live separately in `rd/`.

## Commands

| Command | Purpose |
|---|---|
| `axial [OPTIONS] [-- APP ARGS...]` | Start a session and pass everything after `--` to the application |
| `axial info` | Show the version, license and GitHub link |
| `axial settings` | Edit settings and arrange connected displays |
| `axial wmc` | Inspect the panel configuration. Use a session shortcut to open the panel |
| `axial-rd-server [IP]` | Start the server manually. Defaults to loopback only |
| `axial-rd-server passwd USER` | Register an RD account or change its password |
| `axial-rd-client USER@HOST [OPTIONS]` | [Connect, list views or check video](remote-desktop.md) |

Use `--help` on each command for available arguments. `axial`, `axial wmc` and `axial-rd-server` accept `--print-config` to print default YAML and `--check-config` to validate it. `--config FILE` selects only that command's settings. A missing explicit file is an error. Validation does not open a display, bind a port or access credentials.

```bash
axial --check-config --config ./config.yaml
axial wmc --check-config --config ./wmc.yaml
axial-rd-server --check-config --config ./rd.yaml
```

## Session settings

```bash
dir="${XDG_CONFIG_HOME:-$HOME/.config}/axial"
mkdir -p "$dir"
cp -n /usr/share/doc/axial/examples/config.yaml "$dir/config.yaml"
axial --check-config
```

The table shows when changes to `config.yaml` take effect. Axial applies live changes once all seats release their keys and buttons.

| Category | On save | After restarting Axial |
|---|---|---|
| [Displays and placement](#multiple-physical-outputs) | `initial_size`, `initial_position` | `gpu`, connector, mode and origin in `outputs`, `rotations`, `subpixel`, `grid` |
| [Scheduling](#scheduling) | `client_scheduling`, `frame_margin_us`, `client_sync` and sync settings for existing outputs | Adding, removing or reordering connectors |
| [Applications and shell](#launching-the-shell-and-applications) | `terminal` | `shell`, `shell_helpers`, `clipboard_helpers`, `xwayland` |
| [Keyboard](#keyboard-and-japanese-input) | `keyboard`, `shortcuts`, `single_seat_apps` | `ime` |
| [Physical input seats](#physical-input-seats) | `physical_seats` (adding a seat requires a free slot) | `preallocated_seats` |
| [Appearance](#window-appearance) | `theme`, `accent`, `unfocused_border_color`, `window_corner_radius`, `shaders` | `decorations` |
| [Animation](#animation) | `animation`, `thumbnail_fps` | — |
| [Remote access](#remote-access) | `mcp`, `rd_server` (requires `capture: true` at startup) | `capture` |

Desktop notifications (for example, in DMS) and standard error list applied and pending changes separately. Automatic reload continues if the notification service is unavailable. If validation or preparation fails, Axial keeps the running configuration and reports the reason. If only the label style in `wmc.yaml` fails, Axial keeps the previous labels and shows a warning.

Axial creates the default configuration directory at startup if needed, so the first save triggers a reload. It also watches files specified with `--config`. If the directory cannot be watched or only a symlink target is updated, send `kill -HUP <PID>` to the Axial process to reload.

Axial uses defaults even when no file exists. Use `--print-config` to display a sample with default settings, and `--check-config --config ./config.yaml` to validate any file without switching displays.

<a id="single-seat-apps"></a>
### Apps that handle only one Seat

Use this setting if an app works locally but ignores input from RD or MCP. Axial detects most clients automatically, so the default is `[]`.

1. Inspect the window in [WMC](controls.md#wmc), for example with `info #1`, and choose **Copy path**.
2. Paste the path into **Applications → Single-seat compatibility → Add** and select **Apply**. You can also search by name and pick a suggestion. If a script launches the app, choose the executable that connects to Wayland.
3. Quit the app completely and reopen it. To restore automatic detection, select **Remove** on its row and restart the app again.

In the configuration file, list the absolute paths of the executables.

```yaml
single_seat_apps: [/opt/example/bin/editor]
```

New connections from listed apps see only the primary seat (initially `seat0`). Clicking or using WMC can switch which Seat controls the app. This setting grants no access to another Seat's IME text field or clipboard.

### Session and shell

Set the [shell launch command](#launching-the-shell-and-applications) in **Session → Desktop shell**. DMS appears as a preset when installed. Selecting a shell grants no additional permissions to helpers.

- Add only trusted executables to **Trusted shell helpers** and **Clipboard access** using absolute paths. Remove shell helpers before clearing the shell command.
- **X11 applications** allows [XWayland on demand](#run-x11-applications). **Application title bars** controls [client decorations](#title-bars). Both changes take effect next session.

### Remote access

Use [**Remote access**](../../assets/screenshots/remote.png) in Settings to toggle [remote desktop](remote-desktop.md) and [Axial MCP](viewport.md#axial-mcp) independently. Both require `capture: true` at startup (the default).

- **Remote desktop** defaults to off (`rd_server: null`). When you first turn it on in Settings, it listens on `127.0.0.1` for connections from this PC only. To connect from another device, set the [host address](remote-desktop.md#host-setup). Turning it off (`null`) or changing the IP disconnects clients of the server started by Axial. Manually started servers are unaffected.
- Turning off **Axial MCP** (default `mcp: true`) releases its input seats and closes active views, including read-only shares. Other applications can continue capturing.

Changes to **Screen capture** take effect when Axial restarts. Turn off remote desktop before disabling capture. Each interactive RD or MCP session uses one [spare seat](#spare-seat-count). Read-only sharing works with zero.

Under **Axial MCP**, **Pointer move** sets the duration in milliseconds (0–1000, default 0 for instant motion). **Idle timeout** sets how long to wait before releasing idle connections in seconds (minimum 1, default 300). The settings are saved as `mcp_defaults.cursor_duration_ms` and `mcp_defaults.idle_timeout_secs` in `config.yaml`. Restart `axial-mcp` to load them. [Host arguments](viewport.md#mcp-server-options) take precedence and control all input and viewing permissions.

### Initial window size

Set `initial_size` in `config.yaml` as a width and height pair. By default, new windows use half the launch viewport’s width and its full height.

```yaml
initial_size: [50vw, 100vh]
```

Mix the same units as [WMC `resize`](../wmc.md). Integers count grid cells, `px` measures logical pixels, and `vw` and `vh` are percentages of viewport width and height. Use `full` to fill an axis. For example, `[8, full]` gives eight columns and all available height. `[960px, 75vh]` gives 960 pixels of width and 75% of the viewport height.

Changes apply to windows opened after saving. As with WMC, Axial rounds dimensions to grid cells using the entire viewport and respects application size limits. An always-visible panel can overlap the window. Popups and fixed-size windows retain their own dimensions.

### Placement on launch and restore

Choose **Viewport → Placement** in Settings or set `initial_position` in `config.yaml`. It applies to new windows and windows brought back with **Mod + Tab** or WMC `restore`. Restoring keeps the window size.

| Value | Placement |
|---|---|
| `center` | Stack windows at the center |
| `cascade` (default) | Step one cell down and right from the center. Stop each axis at its edge and restart at the center after reaching both edges. |
| `avoid` | Search each row from the top left for free space. Use `cascade` when nothing fits. |

With `initial_size: [50vw, 100vh]` and `initial_position: avoid`, the first two windows sit side by side in an empty viewport with an even number of columns. Dialogs with a parent stay centered.

### Title bars

The default `decorations: none` hides title bars in applications that support decoration negotiation. Set `decorations: client` at the top level of `config.yaml` and restart Axial to use application title bars. Tabs and headers embedded in application content remain visible.

### Run X11 applications

Both installers include `xorg-xwayland` by default and enable the following setting in a new `config.yaml`. To add X11 support later, run `sudo pacman -S --needed xorg-xwayland`, enable this top-level setting in your existing `config.yaml` and log back into Axial.

```yaml
xwayland: true
```

Axial starts Xwayland at login and passes `DISPLAY` to applications. No separate service is needed. Run `echo "$DISPLAY"` in an Axial terminal to see the assigned display. If installed, `xdpyinfo` can test the connection. Set `xwayland` to `false` or omit the key to disable X11 support.

In this prototype X11 apps share one fixed display and one controlling Seat. For direct source builds, follow the [build instructions for image pasting](../xwayland.md#clipboard-and-primary-selection).

## Shortcuts

In **Shortcuts** and **Applications**, click **Record** and hold the keys together. Axial shows the keys and the time left. Release a key to finish. For a modifier-only action, press and release just the modifiers. Press **Esc** alone, click elsewhere, move focus or wait ten seconds to cancel. Axial records one combination on the seat that activated the settings window. To type a shortcut, click the pencil icon.

Window and viewport shortcuts save when you finish recording or confirm a typed shortcut. A conflict appears in the affected row and leaves the previous binding in place. Confirm global app shortcuts in the permission dialog or in **Edit** as described below.

You only need to include settings you want to change. This example binds the terminal to **Mod + Shift + Enter** and uses **J / L / I / K** for movement.

```yaml
terminal: [konsole, --separate]
shortcuts:
  terminal: Mod+Shift+Enter
  resize_full: Mod+F
  minimize: Mod+H
  restore: Mod+Tab
  zoom_in: Mod+PageUp
  zoom_out: Mod+PageDown
  close: Mod+Q
  force_close: Mod+Q
  left: J
  right: L
  up: I
  down: K
```

Include Mod in both `zoom_in` and `zoom_out`. Each press zooms by one wheel notch. Release Mod to return to 1:1.

Each of the eight actions in the [arrow key reference](controls.md#arrow-key-reference) has its own binding. Changing `pan` leaves `pan_boundary` unchanged. Mouse motion also uses `pan`, `carry` and `resize`. Set `carry_resize` for combined mouse movement and resizing, and `focus` for directional keyboard focus.

Set modifiers for the direction keys [per action](../wm.md#arrow-key-operations). This example swaps regions with **Mod + Shift + Arrow** and moves to a boundary with **Mod + Ctrl + Shift + Arrow**. Regular movement and mouse controls stay the same.

```yaml
shortcuts:
  pan_boundary: Mod+Ctrl+Shift
  swap: Mod+Shift
```

With Home as Mod, `Home+Enter` and `Mod+Enter` are the same shortcut. Rebind one of them or set `shortcuts.commands` to `{}` to remove the default Alacritty shortcut.

`terminal` is an array containing an executable and its arguments. No shell is used. `shortcuts` uses physical key names. Letter case does not matter. Specify `Shift` explicitly to type uppercase letters. Only `close` and `force_close` can share a shortcut. For example, if you use `H` for a direction key, also change the minimize binding `Mod+H`.

`close` requests a normal close on press. `force_close` always requires a hold. With a shared shortcut, keep holding after the initial close request to force quit. With a separate binding such as `force_close: Mod+Shift+Q`, tapping that shortcut does nothing. Both configurations require another five seconds of holding after the warning.

Volume keys and rollers that send volume keys adjust the default output in 5% increments (up to 100%) using WirePlumber's `wpctl`. Mute works for output and microphone. Playback controls go to MPRIS players on the same D-Bus session as Axial. Prefer a playing player, then a paused one. If using a dedicated bus, launch the playback application inside Axial as well.

Setting `shortcuts.commands` replaces the default command map. Keep the Alacritty entry below to launch it with **Mod + Enter**.  Use Linux `KEY_*` names (prefix optional), mouse `BTN_*` names, and combinations with modifier keys. An array is a command and its arguments. A string is a built-in operation. Set a key to `null` to disable its default media-key action.

```yaml
shortcuts:
  commands:
    Mod+Enter: [alacritty]
    F13: play_pause
    BTN_SIDE: previous
    Mod+BTN_EXTRA: next
    Mod+E: [dolphin]
    BrightnessUp: [brightnessctl, set, "+5%"]
    MicMute: null
```

Built-in operations are `volume_up`, `volume_down`, `mute`, `mic_mute`, `play_pause`, `play`, `pause`, `stop`, `previous`, and `next`. Devices that send only custom HID reports or `REL_DIAL` are not supported.

### Global shortcuts for applications

Install `xdg-desktop-portal` and start Axial with `./run.sh` or `axial-session`. Launch an app that supports [GlobalShortcuts](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html) inside Axial and request shortcuts from the app. The portal needs to recognize its app ID. Setting `AXIAL_PORTAL=0` disables this feature.

1. Check the app ID and actions. Keep a suggested shortcut or change it with **Record** or the pencil icon. Use one ordinary key with optional modifiers.
2. Under **Allow on**, select the seats that can trigger each action. **Virtual** identifies virtual input seats. **Offline** marks saved seats that are currently disconnected. RD uses a new name on each connection. MCP reuses the grant when it reconnects with the same input name.
3. If a shortcut conflicts with an Axial binding or another action on the same seat, the affected row explains the conflict. Change the key or deselect that seat. Separate seats can use the same key for different actions.
4. Check the count at the bottom and click **Allow selected**. To decline all new requests, click **Deny all**. Removing every seat from a previously allowed action adds it to the revocation count. Confirm with **Save changes** or **Revoke all**. **Cancel** leaves existing grants unchanged.

Once all keys and buttons are released and Axial loads the settings, the app can receive notifications while another window has focus. Shortcuts do not fire while the screen is locked or the focused client inhibits them.

**Shortcuts → Global shortcuts** lists allowed keys and seats by app. Use **Edit → Save** to change a grant or **Edit → Revoke → Revoke shortcut** to remove one. **Back** returns to your draft. You can also edit grants after the app exits. Axial saves grants under `shortcuts.global`. This example lets `seat0` and the MCP seat `writer` use the same action.

```yaml
shortcuts:
  global:
    - app: org.example.Keys
      id: talk
      description: Push to talk
      trigger: Ctrl+Shift+F8
      seats: [seat0, "virtual:writer"]
```

## Window appearance

### Window corners

Set **Appearance → Corner radius** to change the radius in screen pixels. The default is 10 px. Enter a whole number from 0 to 255 in the number field. Use 0 for square corners.

```yaml
window_corner_radius: 10
```

Corners touching a Viewport corner stay square. A window filling the left half of the screen has rounded corners only on its right. Small margins left by the grid do not matter. All four corners are square in fullscreen.

When you move or resize a window into or out of a screen corner, only the affected corners change shape. They use the same `animation.duration_ms` and `animation.easing` as other window motions. Set the duration to 0 for an instant change.

### Unfocused border

Open **Appearance → Unfocused border** to choose a border color for windows without focus. **Desktop** mode opens this picker directly. **Hide border** hides it and **Show border** restores the default color.

In `config.yaml`, specify each sRGB channel from 0 to 1. The default is a muted blue-gray. Set the value to `null` to hide only the unfocused border.

```yaml
unfocused_border_color: [0.32, 0.35, 0.40]
```

## Scheduling

Open **Settings → Graphics → Scheduling** to adjust when Axial requests frames. Selecting a mode changes the diagram. Select **Apply** to [preview the changes](#when-changes-take-effect) and **Keep changes** to save them together in `config.yaml`. Reloading the configuration cancels an unconfirmed preview. When editing a different configuration file, **Save file** updates only that file.

**Spread, Batch and Hybrid are experimental and scheduled for removal.** Choose the default Immediate for long-term use.

| Frame callback timing | When Axial sends callbacks |
|---|---|
| Immediate | As soon as an app is eligible. |
| Spread | Work back from composition, giving the highest priority the last slot. |
| Batch | Notify all apps together, allowing time for the slowest app. |
| Hybrid | Reserve the full top-priority slot, then halve the spacing at each lower rank. |

<img src="../../assets/screenshots/scheduling.png" width="720" alt="Hybrid places the highest priority closest to image selection and narrows the spacing for lower ranks">

The diagram shows four example apps, ordered by priority. Time runs left to right. The short ticks mark callbacks, thick bars show estimated response time and thin bars show the margin. The right edge marks image selection. The diagram uses illustrative timings.

- **Frame margin (µs)** adds a fixed allowance to each estimate for app response, preparation and delivery.
- **Displays** controls sync, period and priority. An empty period follows the refresh rate. The preview includes only connectors selected from `config.yaml` at startup. Changes to rows marked for restart are saved for later. With automatic detection, select **GPU and startup → Customize** and start Axial with those connectors first.
- **Applications → Add app** accepts a Wayland app ID or X11 class. Leave the period blank to remove the app-specific limit. Use **Edit** to update or remove a rule.
- Spread and Hybrid prioritize the keyboard-focused window. Press **Mod + /** and enter `priority #12 2` or `priority viewport 1` to override priority until the target closes. Use `auto` to clear an override.

## Animation

The same curve controls movement, zoom, resizing, visibility changes and focus transitions. The default window border keeps its width and blends between the unfocused color and the accent as focus changes. When animation settings change, finish in-progress animations at their target positions and use the new settings for the next operation.

```yaml
animation:
  duration_ms: 150
  easing: [0.25, 1.0, 0.5, 1.0]
  mod_zoom: 0.90
  grid_opacity: 0.06
```

Specify `easing` in `cubic-bezier(x1, y1, x2, y2)` order. X represents time from 0 to 1. Y is progress and may be below 0 or above 1. Limit control points during scaling so an extreme curve does not invert the size.

| Motion | `easing` |
| --- | --- |
| Starts quickly and stops slowly (default) | `[0.25, 1.0, 0.5, 1.0]` |
| Constant speed | `[0, 0, 1, 1]` |
| Accelerates and decelerates gently | `[0.42, 0, 0.58, 1]` |
| Overshoots slightly, then returns | `[0.34, 1.56, 0.64, 1]` |

`duration_ms` ranges from 0 to 2000 milliseconds. 0 switches immediately. `mod_zoom` is the scale factor while Mod is held (0.05–1). `grid_opacity` is the background grid opacity (0–1. 0 hides it).

### Update Rate While Zoomed Out

Set `thumbnail_fps: 5` to limit frame callbacks to five per second per Surface for Windows visible only outside the 1:1 frame while zoomed out. Normal updates resume as soon as any part of a Window enters any 1:1 frame. Use `0` to defer callbacks or the default `null` for no limit. This does not limit composition or applications that render on their own.

## Follow the Shell colors

Set `theme: relative` in `config.yaml` to follow the light or dark preference, accent color and high contrast setting published by the [XDG Settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html). No Shell plugin is required. Return to the default `theme: fixed` to disable this behavior.

Axial chooses background and text colors based on the color scheme and contrast. It draws the background below the wallpaper. The accent applies to focus borders, the Mod grid and Viewport borders. Custom shaders receive it as their standard color. Open Settings, Info and WMC panels update in place. Explicit overrides in `wmc.yaml` take priority in WMC.

Shell-specific colors may differ. If the accent is unset, Axial picks a default for the color scheme. If the portal cannot be read, Axial keeps its current colors.

In **Fixed** mode, selected items and sliders in Settings reflect the accent as you edit it. Settings and WMC adjust the lightness of backgrounds and accents only when contrast is low. Saved colors, swatches and preview borders keep the original values.

Until **Desktop** colors arrive, Settings and its previews use default colors. You can still adjust zoom and grid opacity.

**Application colors** can follow the desktop even with `theme: fixed`. For Qt apps launched by Axial, `QT_QPA_PLATFORMTHEME` defaults to `xdgdesktopportal` unless already set. On Xwayland, Axial publishes the GTK theme name through XSettings and selects a matching light or dark variant when available.

Apps may override the desktop preference. If a background stays the same after a switch, try reopening the app.

## Border and grid shaders

In **Shaders**, `Built-in` means Axial is using the default effect. Clear a path and press Enter to restore it.

To check the effect, set **Window border** to [duotone.slang](../../../examples/shaders/duotone.slang) and focus another window. The focused window keeps a thick blue-to-violet border. While zoomed out, `viewport_border` applies to both your normal view and other Viewports.

Try [a single sweep of light when a window gains focus](../../../examples/shaders/sweep.slang) or [a subtle violet outer edge](../../../examples/shaders/focus.slang). You can also try [Viewport corner marks](../../../examples/shaders/viewport.slang) and [a dotted grid](../../../examples/shaders/grid.slang) independently.

With the Arch package, enter an absolute path to a file in `/usr/share/doc/axial/examples/shaders/`. To edit the examples, copy them from the repository root as shown below and enter the paths you want in **Shaders** or `config.yaml`.

```bash
dir="${XDG_CONFIG_HOME:-$HOME/.config}/axial/shaders"
mkdir -p "$dir"
cp examples/shaders/*.slang "$dir/"
```

```yaml
shaders:
  window_border: shaders/duotone.slang
  viewport_border: shaders/viewport.slang
  grid: shaders/grid.slang
```

Paths are relative to the configuration file. Omit a key or use `null` for the built-in appearance. Custom shaders require `slangc`. Use only trusted files. Run `axial --check-config` to check compilation and the interface. After editing a Slang file, save `config.yaml` again or send SIGHUP to Axial to reload it.

Define `decorate` in each file. One function draws both focus states and the transition between them. This example makes the inner pixel of the border stronger as the window gains focus.

```slang
float4 decorate(Decoration d) {
    float edge = d.edgeDistance();
    if (edge >= 2.0) return 0.0;
    return d.color * (edge < 1.0 ? 1.0 : lerp(0.4, 1.0, d.amount));
}
```

| Input | Meaning |
| --- | --- |
| `pixel`, `size`, `uv` | Position from the top left and rectangle size in screen pixels, plus relative position (0–1). `edgeDistance()` measures the distance in pixels to the outline, including its curves |
| `radius` | Current radius of the nearest corner in quarter-pixel increments, or 0 for a square corner. Axial clips the result to the outline |
| `origin`, `viewportSize` | Rectangle origin in the Viewport and the full Viewport size in screen pixels before output rotation |
| `baseColor`, `activeColor`, `color` | Unfocused, focused and current blended colors. Viewport borders and grids blend from transparent to their configured color |
| `active` | True when the target is focused or the Mod guides are being shown |
| `progress` | Elapsed fraction of the focus transition or the camera movement for guides, always 0 → 1 |
| `amount` | Eased focus or guide strength (0–1). Reversing a transition continues from the current value |
| `motionProgress` | Elapsed fraction of a window opening, moving or resizing (0 → 1), independent of focus |
| `phase`, `pitch` | Grid offset and spacing in screen pixels. Use `pixel + phase` for grid coordinates |

Elapsed fractions use `animation.duration_ms` and equal 1 after the transition or when duration is zero. Input and output colors use linear RGB with premultiplied alpha. A border shader covers the entire rectangle, so return `0.0` wherever the content should show through.

## Physical input seats

**Settings → Input seats** lists keyboards and mice together. Each seat has its own pointer and keyboard focus.

### Use one keyboard and two mice

1. Select **Add seat** and rename the new seat to `Guest`. The first seat, `seat0`, is the primary seat.
2. Under **Device assignments**, select a different seat for each mouse and both seats for the shared keyboard. Unassigned devices go to the primary seat.
3. Click a text field with the `Guest` mouse and type. Click another field with the `seat0` mouse to type there with the same keyboard.

<img src="../../assets/screenshots/seats.png" width="720" alt="Two mice assigned separately to seat0 and Guest, with G913 KEYBOARD shared by both">

A shared device sends input to **one seat at a time**. The last key or button press among its assigned seats selects the destination. Moving a pointer or scrolling keeps the current selection. A key combination or drag stays with the seat where it began.

Press and release **Mod + F6** on the shared keyboard to cycle through its seats in configuration order. Typing resumes in the window focused on the selected seat. Change the binding under **Shortcuts → Next seat**. See [keyboard focus rules](../wayland.md#shared-devices-and-keyboard-focus).

Select **Refresh** after plugging in devices. Interfaces that libinput groups together appear on one row. **Show all & paths** reveals paths and extra devices such as power buttons.

### Spare seat count

**Spare seats** sets how many extra seats Axial reserves at the next start. With the default of **16 spares** and two physical seats configured at startup, applications see 18 seats in total. Physical seats added later share the reserve with interactive RD and MCP sessions.

- **Live changes** — Assignments, additions, removals and renames save automatically and take effect after all keys, buttons and gestures are released. If there are too few free slots, Axial keeps the current assignments and connections and reports that a restart is required.
- **After restart** — Axial applies the new reserve count and updates the `wl_seat.name` values advertised to applications. If your existing `config.yaml` still has `preallocated_seats: 1`, select **16** under **Spare seats** and restart Axial to use the new default.

### Assign devices in the configuration file

To share a device, include its path in each seat’s `devices` list. The first mouse is unassigned in this example, so it goes to `seat0`. Replace the paths with your own.

```yaml
physical_seats:
  - name: seat0
    devices:
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd
  - name: Guest
    devices:
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:3:1.0-event-mouse
shortcuts:
  next_seat: Mod+F6
```

Use unique names of 1–32 ASCII letters, digits, hyphens or underscores. Only the first (primary) seat can use `seat0`. Names starting with `reserved-` are reserved.

Settings prefers the port-specific `by-path` link and uses `by-id` when no port link exists. Reconnect a device assigned by port to the same port. Saved assignments remain visible while devices are disconnected. Devices without stable paths use the primary seat.

## Keyboard and Japanese Input

On **Keyboard**, select **Choose** to browse the system XKB registry. Search by name or code (such as `Japanese` or `jp106`), then click a result or use **↑ / ↓** and **Enter**. You can also type codes directly.

- **Layout** sets the key mapping. **Model** identifies the physical keyboard. **Variant** lists choices for the selected layout. Changing a layout resets the variant at that position to its default.
- For multiple layouts, enter a list such as `us,jp` in **Layout**, then select the position to edit in **Choose**. The corresponding **Variant** value `,kana` uses the US default and Japanese Kana.
- In **Options**, select an item to toggle it. In an exclusive group, the new choice replaces the previous one. Select **Done** to close the list.

- For a Japanese keyboard, use `keyboard.layout: jp` and `model: jp106`. An English layout example is `us` and `pc105`. The default repeat starts after a 600 ms hold and repeats 25 times per second. Set `repeat_rate: 0` to disable it.
- With the default `ime: fcitx5`, `gdbus` passes a separate Wayland connection for each seat to Fcitx5 on the session bus. D-Bus starts Fcitx5 if needed. If the TTY has no session bus, prefix the launch command with `dbus-run-session --`.
- Add Mozc to Fcitx5. To prefer Wayland text input, Axial sets `GTK_IM_MODULE` to an empty value and sets `QT_IM_MODULES=wayland;fcitx`. It retains `QT_IM_MODULE=fcitx` for older Qt versions. `ime: ibus` sets `ibus` for both. `ime: inherit` inherits the launcher's environment.
- To keep local, RD and MCP input modes separate, open Fcitx5 and set **Global Options → Behavior → Share Input State** to **No** (`ShareInputState=No`). Selecting **Fcitx5** under **Keyboard → Text input** in Axial shows these instructions. Axial leaves your Fcitx5 settings unchanged.
- [Per-seat composition](../wayland.md#ime-seat) requires the application to enable `text-input-v3` on the seat in use. If a Qt app such as Konsole accepts Japanese input only on the primary seat, add it to [Applications → Single-seat compatibility](#single-seat-apps) and restart the app.
- If modes seem linked, open two terminals in separate processes. Press the Japanese toggle key in one and type `A` followed by Enter in each. The tray and `fcitx5-remote -n` alone cannot tell you which seat will type “あ” or “a”. Use `key` to check MCP input. The `text` action bypasses the IME.
- With XIM or the GTK and Qt `fcitx` modules, the app and Fcitx5 manage input state. RD and MCP may share a mode when using the same field even with `ShareInputState=No`.
- In a terminal, briefly press `a` and verify that one character is entered. Then press the Fcitx5 toggle key (for example, Halfwidth/Fullwidth or Ctrl + Space), type `nihon`, press Space, then Enter to commit “日本”.

## Launching the Shell and Applications

### Dux Modular Shell (DMS) example

Choose **1** during [installation](../guide.md) or run `bash ./install.sh --dms`. To add [DMS](https://duxlabs.dev/docs/dms/installation/) manually while keeping your settings on Arch Linux / CachyOS, run `sudo pacman -S dux-shell grim`.

For manual setup, [download the example](../../../examples/dms.yaml) and merge it into `~/.config/axial/config.yaml`. Add entries under your existing `shortcuts` and `commands` keys to avoid duplicate keys. Disable any separate DMS systemd autostart, then log in again.

```yaml
shell: [dms, run]
shell_helpers: [/usr/bin/dms]
clipboard_helpers: [/usr/bin/dms]
theme: relative

shortcuts:
  screenshot_editor: []  # Print Screen saves a PNG directly with grim.
  commands:
    Mod+Enter: [alacritty]
    Mod+Space: [dms, ipc, call, launcher, toggle]
    Mod+V: [dms, ipc, call, clipboard, toggle]
```

Press **Mod + Space** to toggle the launcher. From a terminal, run [`dms ipc call launcher toggle`](https://duxlabs.dev/docs/dms/keybinds-ipc#launcher).

Open DMS history with **Mod + V**, select an item, then press **Ctrl + V** in the destination app. DMS collects and stores history.

To interact with windows through the gaps beside the Island, [turn off scrolling in the empty strip](workarounds.md#dms-island).

<a id="dms-notifications"></a>
**Read notification details.** The compact Island may show only the summary. In the DMS bar settings, open **Notifications** and enable **Expand by default** to see the body on arrival. Enable **Use standard popups** for regular popups. Axial marks the force-quit warning as Critical, but DMS controls its size.

**Print Screen** uses grim to capture the active Viewport and save it directly as a PNG. See [terminal captures and output selection](sharing.md#screenshots).

`theme: relative` follows the colors published by the XDG Settings portal.

Only list trusted absolute executable paths in `clipboard_helpers` (default `[]`). These programs can read and write the clipboard and primary selection even when launched independently. If a history tool uses `wl-paste --watch` or `wl-copy`, add only the executables it needs. Log in again after changes.

`shell` is an array of an executable and its arguments. The default `[]` does not launch a Shell. Axial continues running if the Shell exits.

Axial uses built-in AOSP cursor shapes. Your pointer stays black with a white outline in every theme. In other viewports it matches the outline of your viewport. Set `XCURSOR_SIZE` at startup to choose their size (default 24, range 1–128 px). The wait cursor is static. Applications that supply their own cursor images keep them.

DMS 2.2 launches its UI as `dms qs`. If your existing configuration still lists `shell_helpers: [/usr/bin/qs]`, change the path to `/usr/bin/dms` as shown above.

List trusted executables that the Shell starts directly in `shell_helpers`, using absolute paths. The default `[]` grants management access only to the Shell itself. Restart Axial to apply changes.

Registered children can select, minimize, maximize, and close windows, read and write the clipboard and primary selection, and query lock key state. Listing a general-purpose interpreter grants these permissions to the code it runs. In a startup script, use `exec` to replace the script with the Shell.

Pass Axial's Wayland connection to launched applications and inherit the user's profile settings. Do not automatically modify or delete legacy dedicated directories.

On systems with GPU sharing support, expose linux-dmabuf. Supported formats are single-plane ARGB8888 and XRGB8888. The rendering method selected by an application also depends on the application and driver. Compare behavior with `es2gears_wayland -info` and `GSK_RENDERER=cairo zenity --info`.

### When VS Code or Edge Opens on Another Desktop

VS Code and Edge Dev may forward a new-window request to a running process using the same profile. The new Window appears on the Wayland server to which that process is connected. For example, if servers are started in order A then B, and the application is first opened on B, launching with `--new-window` from A still opens it on B.

To use the application in both sessions at once, specify a separate profile from a terminal inside Axial. Each command creates a temporary profile for that launch.

```sh
code --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/code.XXXXXXXX")" .
microsoft-edge-dev --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/edge.XXXXXXXX")" about:blank
```

After confirming it opens correctly this way, to use your usual settings, close the same application in the other session and then launch it normally in Axial. Temporary profiles do not inherit your usual settings or sign-in state.

## Multiple Physical Outputs

Open **Settings → Graphics → Arrange displays** to position connected physical displays.

1. Select a display and choose its clockwise rotation. Drag it to snap to a neighboring edge. **Row** and **Column** arrange all displays horizontally or vertically.
2. For precise positioning, enter the top-left **X** and **Y** in pixels. Values increase to the right and down. Each display must be reachable across shared edges. Overlapping displays prevent applying the layout.
3. Select **Apply** to try the layout and rotation. Check the image and pointer movement, then select **Keep changes** within 15 seconds to save. If the display is unusable, wait for Axial to restore the previous layout. Use **Refresh** after connecting or disconnecting a display or changing the layout with another tool.

Open **Graphics → GPU and startup** to select the rendering GPU. Leave **Automatic** selected to favor paths that minimize cross-GPU transfers for the requested connectors and connected displays. See [selection priority](../outputs.md#selection-priority).

To pin a GPU, check its name and connected ports and select its row. Axial saves your choice automatically and applies it at the next startup. Select **Refresh** to rescan. If the selected GPU is missing, choose **Automatic** to clear the `gpu` override before restarting.

Run `axial --list-gpus` to list render candidates, connected ports, automatic modes and refresh rates available at each preferred resolution. For manual configuration, use an absolute DRM node path. Settings prefers a stable `/dev/dri/by-path/` link when available. Select a connector independently with `--output`.

```yaml
gpu: /dev/dri/by-path/pci-0000:00:02.0-render
```

A command-line option such as `--gpu /dev/dri/renderD128` overrides the configuration. Startup fails if the selected GPU is unavailable. You can try a display card without Vulkan when [both GPUs can share DMA-BUFs](../outputs.md#render-gpu-and-display-card). Simultaneous display across multiple cards is experimental and still needs hardware verification.

**GPU and startup → Physical displays** defaults to **Automatic**. Keep this setting if you sometimes start Axial with an external monitor unplugged.

Choose **Customize** to fix the display list. Use **Add** and **Remove** to select displays and **Make primary** to change the primary display. Choose **Auto** or a supported refresh rate at each display’s preferred resolution. **World origin** sets the lower-left corner of the region each display sees. Use DMS or another output manager for physical arrangement and rotation.

Changes save automatically and take effect on restart. **Axial cannot start if a selected display is missing or its requested rate is unavailable.** To restore automatic detection, choose **Use automatic** or set `outputs: []` in `config.yaml`.

```yaml
outputs:
  - {connector: card1-eDP-1, hz: 60}
  - {connector: card2-DP-1, hz: 120, origin: [1920, 0]}
```

The first entry is primary. Omit `hz` for **Auto**. With no `origin`, the primary starts at `[0, 0]` and additional displays extend to the right. Negative coordinates are allowed.

Specifying any of `--output`, `--secondary` or `--hz` overrides the whole `outputs` list for that session. Headless sessions also ignore the list. With only `--output`, start the selected display at its highest resolution and refresh rate. `--hz` searches for the requested frequency at the recommended resolution. For duplicate connector names, prefix the port with the card name from `axial --list-gpus` as shown below. Unique names can use the short form, such as `DP-1`.

```bash
axial --output card1-DP-1 --hz 60 --secondary card2-DP-1 30 3840 0 --duration 120
```

`--secondary connector Hz X Y` may be specified repeatedly. X and Y are the additional display's lower-left World coordinates. Right and up are positive. Negative coordinates are allowed. The central grid area aligns to the nearest intersection. Specify `0 0` to show the same area as the primary display. Each display has its own refresh cycle and Buffers.

By default, new displays appear to the right of the primary. Use a Wayland output manager such as DMS, wdisplays or wlr-randr to position and rotate physical displays. To place a second 4K display in portrait orientation to the left of the primary, adjust the output name and rotation for your setup.

```sh
wlr-randr
wlr-randr --output DP-6-Viewport --transform 270 --pos -2160,0
```

Negative coordinates place displays to the left or above. Keep all outputs enabled at scale 1 with their current resolution and refresh rate. An unsupported setting rejects the entire change. If you were sharing a display that you rotated, select it again.

Axial saves positions and rotations by output name in `$XDG_STATE_HOME/axial/outputs.json` (normally `~/.local/state/axial/outputs.json`) and restores them on restart or reconnect. To reset the layout, exit Axial and delete that file. Rearranging displays leaves the cameras in place in the World.

Each physical seat can move its pointer across a shared edge in any direction to operate the destination camera with Mod. Do not switch during an operation or Grab. The Shell displays panels and their popups on the output it specifies. If omitted, use the primary display. Screen sharing is selected per output. When a connector is removed, unpublish its `wl_output` while retaining the Viewport, and close the panel and screen share for that output. Select the share target again after reconnecting.

In automatic mode, add newly connected displays on any card opened at startup to the right. When any are explicitly specified, use only the specified connectors. On reconnect, reselect a display mode using the same conditions as startup. Keep a connector disabled if it cannot meet an explicitly requested Hz. Virtual display size remains as configured at startup. See the [physical output specification](../outputs.md) for details.

For displays without a saved layout, set the initial rotation under **GPU and startup → Initial rotation** or in YAML, for example `rotations: {DP-2: 270}`. Use the connector name from the actual machine, and choose the clockwise rendering rotation from 0, 90, 180, or 270 degrees. Unspecified outputs use 0 degrees. At 90 or 270 degrees, arrange and share a 3840×2160 display as 2160×3840.

**GPU and startup → Subpixel layout** sets the panel order reported to Wayland apps per output. **Auto** uses the DRM value and reports `Unknown` when the driver provides no order. Run `axial --list-gpus` to check the driver’s report.

Override only panels whose layout you know, for example `subpixel: {DP-2: rgb}`. Use `rgb` or `bgr` for horizontal layouts, `vrgb` or `vbgr` for vertical layouts, and `none` for displays without a subpixel layout. Specify the native order before rotation, even in portrait mode. Axial reports rotation separately. Changes take effect on restart. Each app decides how to render text.
