# Known issues, workarounds and platform behavior

[日本語](../../jp/guide/workarounds.md) · [User guide](../guide.md) · [Open tasks](../../../todo.md)

Find a symptom below to see how to diagnose it and what has worked. Keep findings that help prevent regressions even after a fix ships.

| Symptom | Status |
|---|---|
| [Logging out through DMS leaves a blank screen](#logout) | Press **Ctrl + Alt + Esc** on the local keyboard |
| [Clicks in the gaps beside the DMS Island do not reach windows](#dms-island) | Turn off **Scroll on empty strip** |
| The title bar’s Close button does not respond | Tap **Mod + Q**. If the application itself is frozen, read the [force-quit precautions](controls.md#common-shortcuts). |
| [OBS exits at startup or lists no capture sources](#obs) | Fix verified in a headless 4K session |
| [X11 apps quit together when an MCP task ends](#xwayland-output) | Use a patched `xwayland-satellite` |
| [Electron windows are visible but ignore input over RD](#electron-seat) | Local and RD Seat handoff verified on hardware with Chromium |
| [Paste fails after switching Seats in GTK 3](#gtk-clipboard) | Use a separate process for each Seat |
| [The half-width/full-width key works only once over Windows RD](#ime) | Manual switching works. Open |
| [Punctuation near Enter is wrong over Windows RD](#jis) | Improvement confirmed on a ThinkPad E14 |
| [An IME on an independent Seat cannot forward keys during screen lock](#lock) | Open. Compare input before and after locking the physical display |
| [DMS exits when a display disappears](#dms) | Fixed and verified by reconnecting a display while locked |
| [VS Code or Edge opens on another desktop](#profile) | Application behavior with a workaround |
| [A 4K display duplicates half the screen or shows bands](#scanout) | Check each symptom separately |
| [Windows RD shows a solid green image](#av1) | Workaround confirmed on Intel Arc |

<a id="logout"></a>
## Logging out through DMS leaves a blank screen

Save your work and press **Ctrl + Alt + Esc on the local keyboard** instead of using the DMS logout button. This lets Axial shut down normally and has been confirmed to bring back the SDDM login screen. Inside the RD client, the same shortcut minimizes the client and keeps the connection open.

When DMS ends the entire session, `sddm-helper` may also receive SIGTERM and the login screen may fail to reappear. After a reboot, run `journalctl -b -1 -u sddm` and look for `Signal received: SIGTERM` followed by `sddm-helper exited with 1` at logout time.

<a id="dms-island"></a>
## Clicks in the gaps beside the DMS Island do not reach windows

Select the affected bar in DMS settings and turn off **Scroll wheel → Scroll on empty strip**. Clicks between the Island and the widgets will reach the window underneath.

DMS 2.2.1 includes transparent gaps in the bar’s input region so it can handle scrolling there. Turning this off also sends wheel events in those gaps to the underlying window. In `~/.config/dms/settings.json`, the corresponding setting is `"islandScrollEmptyStrip": false` on the affected bar in `barConfigs`.

<a id="obs"></a>
## OBS exits at startup or lists no capture sources

Compare the OBS and Axial logs from the same time. These symptoms have separate causes.

- **Exit at startup.** If OBS logs `eglCreateWindowSurface failed` while Axial reports `renderer memory allocation limit exceeded`, older builds counted imported DMA-BUFs against the renderer's 1 GiB budget. Updated builds [account for imports separately](../buffers.md#resource-limits).
- **No capture sources.** An `Invalid binding of zwlr_screencopy_manager_v1 version 2` error means the portal disconnected after requesting v2 from a v1 interface. Updated builds expose ext-image-copy-capture to the portal. See the [screen sharing checks](sharing.md).

Log back into Axial after updating. In a headless session holding 30 imported 4K DMA-BUFs, OBS 33.0.3 started and listed both monitor and window sources.

<a id="xwayland-output"></a>
## X11 apps quit together when an MCP task ends

This applies only to older versions running Satellite. Skip these steps when using the [built-in XWM](../xwayland.md).

When `finish`, an idle timeout or a disconnect removes a temporary viewport, `xwayland-satellite 0.8.3` can crash on a removal notification for an output it never saw. All apps using that X server lose their connection, including those launched outside MCP. Until you have the fix, [use `--share-current` alone to view an existing display](viewport.md#axial-mcp) without creating a temporary one.

Compare the timestamps in this log with the time the apps quit.

```sh
journalctl --user -b _COMM=xwayland-satell -g 'panicked at src/server/mod.rs:831:79'
```

Use a package that includes [upstream fix #560](https://github.com/Supreeeme/xwayland-satellite/pull/560). If your package lacks the fix, you can apply it to 0.8.3 with the following steps. Install the [build dependencies](https://github.com/Supreeeme/xwayland-satellite/tree/v0.8.3#building) first. Check that `~/.local/bin` precedes `/usr/bin` in the `PATH` used to launch Axial and that you have no existing user copy at that path.

```sh
git clone --branch v0.8.3 https://github.com/Supreeeme/xwayland-satellite.git
cd xwayland-satellite
git cherry-pick --no-commit 79aaba68930a674540f7deac8a5dd6106cf15dd7
cargo build --locked --release
install -Dm755 target/release/xwayland-satellite "$HOME/.local/bin/xwayland-satellite"
command -v xwayland-satellite
```

**Save your work and log back into Axial.** Killing the running Satellite process disconnects X11 apps. Other sessions with the same `PATH` also prefer the user copy. When your distribution ships the fix, remove the `~/.local/bin/xwayland-satellite` installed above and log back in.

<a id="electron-seat"></a>
## Electron windows are visible but ignore input over RD

Before the fix, we launched Electron 43 on Wayland and alternated between `seat0` and the [preallocated Seat](viewport.md#assign-a-seat) `reserved-1` on the same window. Both Seats could focus the window in the WM. Only clicks, scrolling and letter keys from `seat0` reached the app. This also reproduces without screen lock or a Windows client.

[Chromium's Wayland implementation](https://github.com/chromium/chromium/blob/main/ui/ozone/platform/wayland/host/wayland_seat.cc#L23-L41) uses only the first Seat it binds on each connection. When tracing `wl_seat`, check the connection that created the window. A separate connection may bind every Seat.

**To switch control**, release keys and buttons, then click the window from the desired Seat. Other windows on the same connection switch with it. Hover alone does not switch control. No per-app configuration is required. See the [routing rules](../wayland.md#connections-using-one-seat-for-input).

On hardware, both the local and RD Seats could operate the same Chromium window. In headless Electron 43, we verified clicks, scrolling and typing from both Seats. A drag prevented handoff, and the original Seat could interact again after the reserve Seat was returned. After a lock request, Axial rejected input from `seat0` while `reserved-1` could still control the same window from an independent Viewport.

<a id="gtk-clipboard"></a>
## Paste fails after switching Seats in GTK 3

**Run the destination app in a separate process for each Seat.** After you copy an image in a Wayland GTK 3 app, windows in that process may keep referring to the image when you paste text copied on another Seat. A separate process lets you paste the text while keeping the image on the original Seat.

GTK 3.24.52 tracks [one clipboard owner per display](https://github.com/GNOME/gtk/blob/3.24.52/gdk/wayland/gdkselection-wayland.c#L1399-L1412). While the app owns the clipboard, [GTK reads the data internally](https://github.com/GNOME/gtk/blob/3.24.52/gtk/gtkselection.c#L1157-L1204). Axial receives no paste request. Cancelling the source would discard the original Seat’s image, so Axial leaves it in place when you switch Seats.

When you paste from X11 to Wayland on the same Seat, Axial can start transferring plain text as soon as X11 reports a new owner, even before the list of formats arrives. Images and other formats are available once the list arrives.

[Single Seat mode](settings.md#single-seat-apps) exposes only the primary Seat. Copies from another Seat are not redirected to the primary Seat.

<a id="ime"></a>
## The half-width/full-width key works only once over Windows RD

**Workaround** — Select Mozc or alphanumeric input from the Shell's input method menu. On a ThinkPad E14 connected to Konsole, the first press switched twice and later presses had no effect. Manual switching still worked.

**Diagnosis** — [DirectInput on Japanese keyboards](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee416757%28v%3Dvs.85%29) can report a key as a toggle. Each physical press alternates between on and off. Axial sends a press and release pair for each transition. Applying this to an ordinary button would double the input.

For a dedicated Kanji key reported as a button, Axial sends a pair on press and consumes any subsequent release. A missing release cannot leave this key held. The cause of the first double toggle on the ThinkPad remains unconfirmed. On headless Axial with no physical screen lock, sending five evdev 41 press and release pairs directly to a preallocated Seat switched Fcitx5 in Konsole five times. This test bypassed Windows input and did not cover a locked physical screen.

Check `kanji`, `keyboard_received`, `keyboard_down` and `keyboard` in [RD input diagnostics](remote-desktop.md#diagnosing-video-and-input). One log line can cover several events. Compare cumulative counts before and after a full key press and release.

<a id="jis"></a>
## Punctuation near Enter is wrong over Windows RD

If the key marked `@` next to P types a bracket on a Japanese keyboard, update the client. DirectInput buffer offsets can differ from physical scan codes. Axial queries [DIPROP_SCANCODE](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee417908%28v%3Dvs.85%29) when it acquires the keyboard. The remote XKB layout determines the character.

With Japanese layouts on both ends, test `@`, `[`, `:` and `]`. Check punctuation and IME switching separately. See [remote keyboard settings](settings.md#keyboard-and-japanese-input).

<a id="lock"></a>
## An IME on an independent Seat cannot forward keys during screen lock

In the same RD connection, try typing plain text and converting Japanese text before and after locking the physical display. Keys the IME leaves unhandled can still fail to reach an application on an independent Seat. Check the Fcitx5 D-Bus path used by Konsole separately from the Wayland virtual keyboard path. See [screen locking](sharing.md#screen-locking).

<a id="dms"></a>
## DMS exits when a display disappears

When DP-5 disappeared from the output list during physical screen lock, DMS sent a `release` request requiring v3 or later on a v1 `zwlr_output_mode_v1` object advertised by Axial. The connection closed. Look for `invalid method 0 (since 1 < 3)` before the `EOF` messages. The cause of the display disappearing remains unknown.

Axial now supports output management v3. A Wayland test client can release heads and modes across repeated disconnects and reconnects. On hardware, DMS stayed running when DP-5 was unplugged and reconnected while the physical screen was locked. Unlocking and input on the independent RD connection also worked.

**Temporary recovery** — If DMS has exited, run `dms run` in a terminal in the same Axial session. Restarting the Shell does not unlock the physical displays. Recovery of the lock screen UI remains unverified.

<a id="profile"></a>
## VS Code or Edge opens on another desktop

A running process using the same profile may receive the new window request. Check which Wayland server that process uses. Try [launching with a separate profile](settings.md#when-vs-code-or-edge-opens-on-another-desktop) from an Axial terminal.

<a id="scanout"></a>
## A 4K display duplicates half the screen or shows bands

- **The left half repeats on the right.** With NVIDIA 620.73.04 and two 4K displays, lowering the refresh rate to 30 Hz stopped the duplication. Stripes remained at the bottom. Compare `--hz 30` and `--hz 60` on the same output. Refresh rate alone cannot establish DSC status. Record `Unknown` if unavailable.
- **Only the top left looks correct and fragments of earlier frames remain.** On an RTX 4070 SUPER, physical output was corrupt even when GPU readback matched. Allocating scanout memory with GBM and rendering into it with Vulkan resolved this symptom. Check the `GBM scanout` startup messages and [test the physical display](testing.md#if-the-4k-display-appears-as-horizontal-bands).

<a id="av1"></a>
## Windows RD shows a solid green image

On Intel Arc, the earlier Vulkan Video path reported successful decode while every NV12 sample was zero before copying. Windows now uses D3D11 Video. Run [`--probe`](remote-desktop.md#diagnosing-video-and-input) at the same resolution with an updated client. Check the `D3D11 AV1` YUV and RGB ranges, then check the displayed image.

---

**Adding an entry** — Briefly describe the symptom, environment, reproduction steps, diagnostic checks, workaround, side effects and hardware verification status. Mark hypotheses as unconfirmed. Track pending work and priorities in the [TODO](../../../todo.md).
