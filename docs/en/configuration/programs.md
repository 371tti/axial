# Applications, shell and remote access

[日本語](../../jp/configuration/programs.md) · [Contents](../index.md)

## Applications and launch keys

Open a row under **Applications** in [Settings](settings.md). Use **Apply** to confirm, **Cancel** or **Esc** to abandon an edit, and **Remove** to delete a binding.

- **Terminal** sets the command and key together. **Home + Enter** opens this terminal by default. Change the separate **Mod + Enter** command under **Launch and media keys**.
- Under **Launch and media keys → Add**, record the key and select an executable under **Launch**. Quote arguments containing spaces or starting with `#`, as in `foot --title "My terminal"`. There is no shell expansion. Choose **Media** for built-in actions or **Unbind** to disable the default action.
- **Command palette → Add** sets a key and initial text for [WMC](../controls/wmc.md). Keep the trailing space in `"move "` to start typing a target directly.
- **Screenshot editor** takes a command that reads PNG from standard input. Choose **Save directly** for [automatic saving](../integrations/sharing.md). A custom Print Screen binding takes precedence.

This changes the terminal to foot and keeps **Mod + Enter** bound to Alacritty. Include all bindings you want to keep because `commands` replaces the entire map.

```yaml
terminal: [foot, --title, "My terminal"]
shortcuts:
  commands:
    Mod+Enter: [alacritty]
    Mod+E: [dolphin]
    F13: play_pause
    BTN_SIDE: previous
    MicMute: null
```

Volume actions use `wpctl` in 5% steps up to 100%. Playback actions reach MPRIS players in the same D-Bus session, preferring playing and then paused players. See [keys and action names](../reference/config.md#shortcuts).

## Apps that support one seat

If an app accepts local input but misses RD or MCP input, override automatic detection.

1. Select the window with a WMC command such as `info #1`. Use **Copy path** for the executable that connects to Wayland.
2. Paste it into **Applications → Single-seat compatibility → Add** and press **Apply**.
3. Quit the app completely and relaunch. New connections see only the primary seat. Test switching control by clicking or using WMC. This grants no extra access to other seats’ clipboards or IME fields. To revert, **Remove** the entry and restart the app.

## Session and shell

Set the startup command under **Session → Desktop shell** and log in again. If using a wrapper script, use `exec` to replace it with the shell. Axial keeps running if the shell exits. See [DMS, X11 and clipboard setup](../integrations/desktop.md).

- Direct children listed under **Trusted shell helpers** can manage and close windows, read and write the clipboard and primary selection, and query lock keys. Listing a general-purpose runtime extends those privileges to code it runs. Remove helpers before clearing the shell.
- **Clipboard access** allows selection reads and writes even when launched independently. List only trusted executables in either field.

## Windows opening on another desktop

VS Code and Edge may forward requests to a process already using the same profile. Quit the instance in the other session or try a temporary profile in Axial. Each invocation creates a new directory without your usual settings or logins.

```sh
code --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/code.XXXXXXXX")" .
microsoft-edge-dev --user-data-dir="$(mktemp -d "$XDG_RUNTIME_DIR/edge.XXXXXXXX")" about:blank
```

## Remote access

Start Axial with **Screen capture** enabled under [**Remote access**](../../assets/screenshots/remote.png). Switch off **Remote desktop** before disabling capture.

- First enabling [RD](../integrations/rd.md) in Settings selects the local address `127.0.0.1`. Changing it or disabling RD disconnects clients of the server Axial launched. Manually started servers continue running.
- Switching off [Axial MCP](../integrations/mcp.md) releases interactive seats and closes viewing sessions. Other capture clients continue. The next `axial-mcp` process reads the pointer duration and idle timeout. Host arguments take precedence.
