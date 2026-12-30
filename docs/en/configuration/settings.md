# Settings and YAML

[日本語](../../jp/configuration/settings.md) · [Contents](../index.md)

Press **Super + /** to open [WMC](../controls/wmc.md), type `settings` and press **Enter**. From a terminal, run `axial settings`. If Settings is already open in this Wayland session, either method returns to the page you were editing.

![Previewing borders and corners in Settings](../../assets/screenshots/settings.png)

Type `Hybrid` in **Search settings** and press **Enter** to jump to frame scheduling. In number fields, press **Enter** or move focus to accept an edit, or **Esc** to cancel. The reset arrow beside a field restores its default.

| Page | Guide |
|---|---|
| Appearance · Motion · Viewport | [Colors, motion and window placement](appearance.md) |
| Graphics | [Layout, startup GPU and scheduling](displays.md) · [Shaders](shaders.md) |
| Keyboard · Shortcuts · Input seats | [Keymaps, bindings and shared devices](input.md) |
| Applications · Session · Remote access | [Launch commands, permissions and connections](programs.md) |

## Saving and previewing

- Settings saves ordinary changes automatically when you pause. Fields marked **Applies when Axial restarts** keep their current values until the next session.
- In **Arrange displays** and **Scheduling**, press **Apply** to try changes. Check the display and controls, then press **Keep changes** within 15 seconds. **Revert**, **Esc**, closing the window or letting the timer expire restores the previous settings. Before the trial, **Reset** or leaving the page discards edits.
- **Edit config.yaml** opens the same file in an external editor. Settings picks up external edits automatically. If edits conflict, **Discard edits** drops unsaved UI changes and reloads the file. Saving YAML directly skips the preview.

![Confirmation during a trial](../../assets/screenshots/confirm-settings.png)

## Choosing and checking a file

Files live in `$XDG_CONFIG_HOME/axial/`, or `~/.config/axial/` if the variable is unset or relative. Create only the files you need and include just your changes. See the [key reference](../reference/config.md) for types, defaults and when changes take effect.

| File | Purpose | Check |
|---|---|---|
| [config.yaml](../../../config.yaml) | Axial session and Settings | `axial --check-config` |
| [wmc.yaml](../../../wmc.yaml) | [Panel](../controls/wmc.md) and name labels | `axial wmc --check-config` |
| [rd.yaml](../../../rd.yaml) | [RD server](../integrations/rd.md) port and video | `axial-rd-server --check-config` |

Replace `--check-config` with `--print-config` to print the defaults. `--config FILE` selects a file for that command alone. Checks fail if an explicit file is missing. To check a working copy, use the following command. It opens no display or port, so check hardware availability and port use separately.

```sh
axial --check-config --config ./config.yaml
```

To edit a different file, close Settings first and run `axial settings --config FILE`. The running session keeps watching its original file. For Mod and grid size the precedence is [CLI](../reference/cli.md), `AXIAL_MOD` / `AXIAL_GRID`, YAML, then defaults. CLI options also override capture and GPU settings.

## Reloading

After saving, release keys and buttons on all seats and finish any gestures. Desktop notifications and standard error list the changes applied and those waiting for restart. If validation or preparation fails, Axial keeps the running configuration and reports why. If only `wmc.yaml` fails, Axial warns and retains the previous labels.

If directory watching is unavailable or you edited only a symlink target, palette or Slang file, run `kill -HUP <PID>`. Replace `<PID>` with the Axial process ID for that session.
