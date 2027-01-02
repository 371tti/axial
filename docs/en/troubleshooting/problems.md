# Troubleshooting by symptom

[Contents](../index.md)

Locate the last successful step. For startup, check configuration, GPU, then physical output. For input, check the seat, app and IME. For RD, check authentication, video and input in order.

```sh
axial --version
axial --check-config
axial --list-gpus
journalctl --user -b -g 'axial|Xwayland|portal'
```

## Unexpected exit

After returning to the login screen, sign in and run `axial report`. Look for the panic message and backtrace under `[panic]` or the session failure under `[session-error]`. A successful session leaves previous errors intact. Match the incident time to the log. Times ending in `Z` are UTC.

A forced exit or GPU hang may leave no report. Check `coredumpctl list` and `journalctl -k -b -g 'Xid|GPU|oom-kill'`. Use `-b -1` for the previous boot if you restarted the machine.

If only the game closed, check its logs. For Minecraft Java Edition, inspect `logs/latest.log` and `crash-reports/` in the affected profile before launching it again.

## Attach diagnostics to an issue

```sh
axial report
axial report -o axial-report.txt
```

Preview the report with the first command. The second creates a new file readable only by you. If Axial cannot start, run the commands from a TTY as the same user. Nothing is uploaded automatically.

The report includes the OS, kernel, CPU, memory, GPUs and drivers, startup display modes and settings, and recent events. Incident records also include memory usage and thread counts. Repeated sections refer to the first copy. `[Current environment]` describes the system when you ran the command.

**Check the file for private paths, messages and backtrace details before attaching it.** The exporter replaces your home path with `$HOME`. Avoid sharing the full SDDM log, which can contain output from other apps.

Axial keeps the current and previous physical sessions and the latest headless session in `${XDG_STATE_HOME:-$HOME/.local/state}/axial/`. Each backend retains its latest panic and session error separately.

## Login and display

| Symptom | Check |
|---|---|
| Bare background | A working **Super + /** palette means Axial is running. **Super + Enter** requires Alacritty. [Start a shell](../configuration/programs.md) |
| Lost the image after rearranging outputs | For a Settings preview, wait 15 seconds without confirming. Check [connector names and timing](../configuration/displays.md) |
| Duplicate halves or bands at 4K | Compare 30 and 60 Hz on one connector. Check `GBM scanout` in the log and [inspect the monitor](../development/testing.md). Capture can still look right |
| SDDM fails to return after logout | Next time save work and use local **Ctrl + Alt + Esc**. Check `journalctl -b -1 -u sddm` for SIGTERM to `sddm-helper` |
| DMS exits on unplug | Update and sign in again. Run `dms run` in the session to restart the panel. This cannot unlock a display |

## Applications and input

- **Clicks stop at empty DMS islands.** Disable **Scroll on empty strip** for that bar. Scrolls there will also pass through.
- **Electron ignores another seat.** Release all keys and buttons, then click from the desired seat. Other windows on that connection switch too. Check the [input owner](../controls/wmc.md).
- **VS Code or Edge opens elsewhere.** A running instance may have accepted the request. Try a separate profile from a terminal inside Axial.
- **OBS exits on launch.** Check whether `eglCreateWindowSurface failed` coincides with a memory limit. For an empty source picker, check the [portal and capture grants](../integrations/sharing.md).

### Japanese input in Minecraft Java Edition

Check [Fcitx5 and Mozc](../integrations/desktop.md) in a terminal. Press **Mod + /**, type `info Minecraft` and use **Tab** and **Enter** to inspect the game window’s **Protocol**.

- **Xwayland**　If **Enter** sends chat before committing text, try typing `nihon` in Mozc, then press **Space** and **Ctrl + M**. Press **Enter** to send once you see 日本 in the input field.
- **Wayland**　If text stays in Latin characters, check `xwayland: true`, close the launcher completely and restart it under X11. For Modrinth, run `env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 XMODIFIERS=@im=fcitx modrinth-app`. Check the game window’s **Protocol** again.

In a test with GLFW 3.4.0 from LWJGL 3.3.3, Xwayland delivered the committed characters after Enter. Native Wayland delivered Latin characters. The game version and mods can change how the game handles input.

<a id="gtk-clipboard"></a>
### Pasting the previous image after a seat change

Wayland GTK 3 can reuse an in-process clipboard owner. Try a separate destination process per seat. [Clipboard and IME](../integrations/desktop.md)

## Remote access

| Failure point | Next check |
|---|---|
| Before connection | Compare [versions, keys and UDP port](../integrations/rd.md). Greeter and user RD have separate keys and accounts |
| After listing views | Use `--probe --viewport NAME` for a control response and first decode. On a green Windows display, update and compare the `D3D11 AV1` log with the image |
| Japanese input | If the Windows half/full-width toggle works only once, switch through the shell. For punctuation, check layouts. For failures during physical lock, report Fcitx5 D-Bus and Wayland paths separately |

Include version, GPU and driver, resolution and Hz, seat, the shortest reproduction, expected and actual results and logs from that time. [Known issues](../../../todo.md)
