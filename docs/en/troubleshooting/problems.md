# Diagnose by symptom

[日本語](../../jp/troubleshooting/problems.md) · [Contents](../index.md)

Locate the last successful step. For startup, check configuration, GPU, then physical output. For input, check the seat, app and IME. For RD, check authentication, video and input in order.

```sh
axial --version
axial --check-config
axial --list-gpus
journalctl --user -b -g 'axial|Xwayland|portal'
```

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
