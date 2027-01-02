# Troubleshooting by symptom

[Contents](../index.md) · [Bug reports and diagnostic logs](report.md)

[Unexpected exit](#unexpected-exit) · [Login and settings](#login-and-settings) · [Displays and GPUs](#displays-and-gpus) · [DMS](#dms) · [Apps and input](#apps-and-input) · [Japanese input](#japanese-input) · [Screen sharing](#screen-sharing-and-screenshots) · [RD](#remote-desktop) · [MCP](#mcp)

## Unexpected exit

### The login screen reappears

Sign in again and run `axial report`. If Axial cannot start, run it from a TTY as the same user. [Find the affected session](report.md#find-the-incident) and look for these messages.

- `[panic]` identifies the thread, panic message and backtrace.
- `startup client exited` means the app specified with `axial -- COMMAND` failed. With this invocation, even a successful client exit closes the session. Axial keeps running if the panel specified in `shell` exits.
- `GPU completion timed out` means rendering did not signal completion in five seconds. `KMS page flip timed out` means the display did not confirm the buffer switch in five seconds. Axial exits to avoid reusing the buffer. **Neither message identifies the driver as the cause.**

### No log after an exit

`No saved Axial diagnostics.` means Axial found no record to read. **You cannot tell whether the session exited normally.** A forced exit or GPU hang may leave no record.

```sh
coredumpctl list
journalctl -k -b -g 'Xid|GPU|oom-kill'
```

After a reboot, replace `-b` with `-b -1`. If the `report` command itself is missing, check the executable on your path with `axial --version` and `axial --help`. Upgrading cannot recreate missing logs.

### Minecraft closed during play

**The cause of the reported exit is unknown.** If only the game closed, check `logs/latest.log` and `crash-reports/` in the affected profile before launching it again. If the login screen reappeared, compare the Java, Axial and GPU logs for the same period. No link to the [Japanese input problem](#japanese-input-in-minecraft-java-edition) has been established.

## Login and settings

### Only the background appears after login

If the default **Super + /** opens WMC, Axial is receiving input. For a panel, configure [a shell such as DMS](../configuration/programs.md#session-and-shell) and sign in again.

### I cannot find a window I opened

Press **Mod + M**, type part of the app name, then press **Tab** and **Enter** to move to the window. Start with **Mod + C** to bring the window to your current view. Filter windows with the same name using `title:` or `pid:` in [WMC](../controls/wmc.md).

### Super + Enter ignores my terminal setting

By default, **Super + Enter** starts Alacritty. Change it in [Applications](../configuration/programs.md#applications-and-launch-keys) under **Launch and media keys**. The **Terminal** setting defaults to **Home + Enter**.

### The report only says Configuration failed

Errors can quote configuration or shader source, so check the details in a terminal. If you started with a custom file, pass the same `--config FILE` to the check.

```sh
axial --check-config
axial wmc --check-config
```

The first command checks `config.yaml` and the second checks `wmc.yaml`. Neither tests the GPU or monitors.

### Saved changes have no effect

Release keys and buttons and finish gestures on all seats. A failed reload leaves the previous settings in effect. Items marked **Applies when Axial restarts** require a restart. See [Saving and previewing](../configuration/settings.md#saving-and-previewing).

### SDDM does not return after logging out of DMS

**Workaround for the next logout** — save your work and press **Ctrl + Alt + Esc** on the local keyboard. Inside the RD client this minimizes the client. Check `journalctl -b -u sddm` for `sddm-helper` receiving `SIGTERM` and exiting with code 1. After a reboot use `-b -1`.

## Displays and GPUs

### Axial fails to start with a specific GPU or connector

Run `axial --list-gpus`. Check `card`, `render` and `DMA-BUF` for the rendering GPU and `preferred-resolution Hz` for each connector.

- `no compatible Vulkan 1.3 graphics device` requires checking Dynamic Rendering, Synchronization2 and BGRA sampling support. Physical output also needs a DRM node and DMA-BUF import.
- For `unknown or ambiguous connector`, include the card name, e.g. `card2-DP-1`. If the requested connector or refresh rate is unavailable, remove `gpu` and set `outputs: []` in `config.yaml`. Remove any corresponding launch overrides and restart. See [GPU and startup](../configuration/displays.md#gpu-and-startup).

### Lost the image or cannot move the pointer between screens

**During a preview, wait 15 seconds without confirming.** Displays must share an edge. Touching corners are insufficient. To reset a saved layout, exit Axial and move `${XDG_STATE_HOME:-$HOME/.local/state}/axial/outputs.json` aside. See [Layout and rotation](../configuration/displays.md#layout-and-rotation).

**Direct YAML edits and startup GPU or refresh settings do not roll back automatically.** Axial does not support disabling outputs or changing resolution, refresh rate or scale through `wlr-randr`.

### Only the internal or the external display works

Return to automatic connector selection and test each display on its own. A connector stays inactive if the requested refresh rate is unavailable after reconnection. **Simultaneous output across GPUs, mixed refresh rates and reconnection still need hardware verification.** Check the [rendering and display paths](../development/outputs.md).

### A 4K screen duplicates the left half or shows bands at the bottom

**The cause is unknown. No setting has been verified to fix both symptoms.** On two 4K monitors with NVIDIA 620.73.04, lowering the refresh rate to 30 Hz stopped the duplication but left the bands. Compare 30 and 60 Hz on the same connector. Refresh rate alone cannot tell you whether DSC is active.

A separate case of stale image fragments improved with GBM display buffers. Look for `KMS` and `GBM modifier=` in `axial report`. **A clean capture and a successful `--probe` cannot verify the physical display.** See [hardware checks](../development/testing.md).

### Stats show 0 FPS or a dash for GPU time

Zero FPS is normal when a static screen needs no composition. **A dash means no measurement.** The GPU time is unknown. The `--stats` overlay also stops updating while idle. From WMC on another display, select the target with [`info stats viewport:`](../development/performance.md).

## DMS

### The panel is visible but Mod + Space or Mod + V does nothing

Run `dms ipc call launcher toggle` or `dms ipc call clipboard toggle` in a terminal. If the panel opens the requested tool, compare `shortcuts.commands` with the [DMS example](../../../examples/dms.yaml). This setting replaces the entire map, so include any other bindings you want to keep.

### Notifications and the tray stop after selecting and copying text

**`EOF` alone cannot explain a disconnect.** In `axial report`, look for `limit=`, `objects=` and `wl_callback=` on the same connection. Axial now prevents old primary selection offers from accumulating in DMS. Extended use in a real desktop session still needs verification.

### The panel disappears when a monitor is unplugged

Output management v3 support fixed the disconnect with `invalid method 0 (since 1 < 3)`. DMS stayed running during a hardware unplug and reconnect test. If running an older build, update and sign in again.

For temporary recovery run `dms run` in the same session. **It cannot unlock the screen.** A manually started DMS does not automatically acquire the [configured shell’s management permissions](../configuration/programs.md#session-and-shell).

### Clicks on transparent parts of the bar do not reach the window below

Turn off **Scroll wheel → Scroll on empty strip** in the DMS bar settings. Scrolling on those gaps will also reach the window underneath.

## Apps and input

### Electron or another app ignores a second seat

For `input is busy on another seat`, release the keys and buttons on the original seat and end the drag. Click from the desired seat. Single-seat apps switch all windows on the same connection together. If only the primary seat works, add the app to [Single-seat compatibility](../configuration/programs.md#apps-that-support-one-seat) and restart it.

### A shared keyboard keeps typing on the wrong seat

Pointer movement and scrolling do not switch seats. Release the keys, then click with the intended mouse or press and release **Mod + F6**. See [Sharing devices](../configuration/input.md#sharing-devices).

### Global shortcuts work only locally

Check **Allow on** under **Shortcuts → Global shortcuts → Edit**. RD uses a new seat name on reconnection. Shortcuts do not fire while the screen is locked or an app inhibits shortcuts. See [App permissions](../configuration/input.md#app-permissions).

<a id="gtk-clipboard"></a>
### Pasting after a seat switch inserts an old image

**This remains unresolved within one Wayland GTK 3.24.52 process.** Axial cannot force a paste if the app never requests the new content. Separate destination processes for each seat have been verified to paste the correct content. See [Clipboard](../integrations/desktop.md#clipboard).

### VS Code or Edge opens on another desktop

An existing process may accept the launch request. Try a [temporary profile](../configuration/programs.md#windows-opening-on-another-desktop) inside Axial. Creating another viewport does not isolate application processes.

### Some windows keep the old theme

Existing Qt 6 windows and Wayland GTK 3 apps sometimes miss a change. Compare with a newly opened window. **Matching behavior across TTY and display manager sessions still needs hardware verification.**

## Japanese input

### RD and MCP input modes sometimes switch together

**The cause of the intermittent behavior is unknown.** Check Fcitx5’s `ShareInputState=No`. Run two terminal processes, change the mode in only one and type `a` in both. Compare the committed text. The tray icon alone is inconclusive. Use `key` in MCP.

Axial cannot separate state shared by an XIM or direct Fcitx5 connection to the same text field. See [IME settings per seat](../integrations/desktop.md#fcitx5-and-mozc).

### Conversion works locally but fails over RD

Compare the same connection before, during and after a physical screen lock. **There is no verified fix for losing input only while locked.** If conversion always works only on the primary seat, try [single-seat compatibility](../configuration/programs.md#apps-that-support-one-seat).

### Japanese input in Minecraft Java Edition

**No reliable in-game fix has been verified.** First test [Fcitx5 and Mozc](../integrations/desktop.md#fcitx5-and-mozc) in a terminal. Use **Mod + /** → `info Minecraft` → **Tab** → **Enter** to select the game window and check **Protocol**.

- On **Xwayland**, if **Enter** sends the chat message during conversion, try `nihon` → **Space** → **Ctrl + M**. Confirm that 日本 appears before pressing **Enter** to send.
- On **Wayland**, if Latin letters remain, check `xwayland: true`, quit the launcher completely and start it again under X11. For Modrinth, use `env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 XMODIFIERS=@im=fcitx modrinth-app`. Check the game window’s **Protocol** again.

In a test with GLFW 3.4.0 from LWJGL 3.3.3, committed text arrived after Enter on Xwayland. Wayland did not convert it. The game version and mods can change the input path.

## Screen sharing and screenshots

### OBS exits as soon as it starts

An older issue with OBS reporting `eglCreateWindowSurface failed` while Axial reported `renderer memory allocation limit exceeded` was fixed by accounting for DMA-BUF imports separately. OBS 33.0.3 started in a 4K headless test. **The EGL error alone cannot identify the cause.** Current builds distinguish `DMA-BUF import limit exceeded` from `renderer-owned memory limit exceeded`.

### OBS or Discord offers no screen or window to share

Check `AvailableSourceTypes` in the [portal diagnostics](../integrations/sharing.md#if-sharing-fails). `u 1` offers monitors only and `u 3` also offers windows. When launching Axial directly use `--screencopy`. The `--capture` option for RD and MCP alone cannot enable this.

### I cannot find the PNG after pressing PrintScreen

Check that `/usr/bin/grim` exists and look for custom bindings on `Print` or `SysRq`. If you enabled a [screenshot editor](../integrations/sharing.md#screenshots), save from the editor. For direct saves check `GRIM_DEFAULT_DIR`, the XDG pictures folder and the working directory in that order.

### grim works but Flameshot fails

Flameshot uses the Screenshot portal. Check the [required packages](../integrations/sharing.md#screenshots), sign in again and try `flameshot gui`. Region selection worked in an isolated Flameshot 15 test. **Selection coordinates on a landscape and portrait monitor pair still need hardware testing.**

### Streaming continues after locking

**Locking the physical screen cannot stop all streams.** Independent viewports and individual windows can still be streamed. Stop the streams or servers before locking to end all sharing. Select physical displays again after unlocking. See [Screen locking](../integrations/sharing.md#screen-locking).

## Remote desktop

### Cannot connect from another PC or get video after listing displays

A server listening on `127.0.0.1` only accepts connections from the same PC. Check the [host address](../integrations/rd.md#enable-the-host), UDP port (default 4433) and versions at both ends. Substitute the account, address and display name below.

```sh
axial-rd-client alice@192.168.1.10 --list
axial-rd-client alice@192.168.1.10 --probe --view-only --viewport DP-5-Viewport
```

`--list` verifies authentication and listing only. `--probe` tests the first frame through decoding and color conversion. **It does not test actual display or input.**

**The green screen issue on Windows has no verified fix on the current client.** Compare the `D3D11 AV1` output with the actual picture.

### Viewing works but an interactive connection fails

`--view-only` uses no spare seat. For `cannot claim seat`, check for a name conflict and [available seats](../configuration/input.md#spare-seats). Disconnect an unused RD session or end an MCP task with `finish({})`. Changing the number of seats requires a restart.

### RD disconnects at login

The [greeter connection](../integrations/greeter.md#share-the-login-screen) does not carry over into the desktop. Reconnect to the user’s RD server. The greeter accepts just one connection, including viewers.

### The Windows half/full-width key switches twice, then stops working

**The cause is unknown and the issue remains unresolved.** For now, switch manually from the shell. Use `--stats` to compare the first and subsequent presses. Each press and release should increment `keyboard_down` by 1 and `keyboard` by 2. See [Input diagnostics](../integrations/rd.md#diagnose-video-and-input).

If only symbols near Enter are wrong, check the client version and the host’s [XKB layout](../configuration/input.md#keyboard).

### Android sends Latin letters but cannot commit Japanese text

**Direct text commits require a field that supports `text-input-v3`.** Focus a compatible field and retry. See [Android controls](../integrations/rd.md#android).

## MCP

### Cannot control a shared display

**`--share-current` and `--viewport` are view-only.** Input works only on a work view created with `--create 1280x720 --input`. An independent view still uses the same World. See [Permissions](../integrations/mcp.md#choose-permissions).

### The text tool fails

For `no enabled text-input-v3 at keyboard focus`, click a compatible field. For unsupported fields send keystrokes with `key`. For `input method is composing`, commit or cancel the composition before retrying.

### Stale observation_id or a work view disappears after a pause

Run `observe` again on the work view and use the new ID. After an idle timeout (300 seconds by default), recreate the work view with `start`. Restart `axial-mcp` on the host to reopen a closed share. See [Finish and reconnect](../integrations/mcp.md#finish-and-reconnect).
