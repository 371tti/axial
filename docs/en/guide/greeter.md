# Axial and RD before login

[日本語](../../jp/guide/greeter.md) · [User guide](../guide.md) · [Desktop RD](remote-desktop.md)

The login screen and the desktop run **separate Axial processes**. The login screen's RD credentials give access only to that screen. Signing in to the OS ends the connection. To reach the desktop, reconnect to the user's own RD server if enabled.

```text
greetd
  ├─ dedicated account → axial greeter → login UI + optional RD
  │                       successful sign-in → UI exits → RD and Axial exit
  └─ signed-in user    → axial-session → desktop Axial + user's RD
                          logout → fresh login screen
```

## greetd and DMS Greeter

This integration is experimental. Installing Axial leaves the system display manager unchanged. Keep a recovery path through another TTY and avoid running two display managers on the same VT.

1. Install greetd, a Wayland login UI and Axial. Check that `/usr/share/wayland-sessions/axial.desktop` points to `Exec=/usr/bin/axial-session`.
2. Use a dedicated unprivileged account, called `greeter` in the example. Keep other applications off this UID. The greeter needs `GREETD_SOCK` from greetd, its own private `XDG_RUNTIME_DIR` (0700), and device access through libseat for physical displays.
3. For the [example](../../../examples/greetd.toml), prepare DMS storage with `sudo install -d -m 700 -o greeter /var/lib/axial-greeter`. Packages include the example at `/usr/share/doc/axial/examples/greetd.toml`. Keep the distribution's VT and service conflict settings. Adjust the account and executable paths in `[default_session]` in `/etc/greetd/config.toml`.
4. Start without RD first. Select **Axial** at login and check that logging out brings the login screen back.

The [standard launcher](https://github.com/duxlabs-dev/dux-greeter/blob/v2.2.2/core/internal/launcher/compositor.go) in DMS Greeter 2.2.2 does not accept `--command axial`. The example starts `dms-greeter run` in the foreground under Axial. [Upstream describes this as a preview path](https://github.com/duxlabs-dev/dux-greeter/blob/v2.2.2/core/cmd/dms-greeter/shellapp.go). The actual UI requested `axial.desktop` against a mock greetd server. Real PAM authentication and VT switching still need verification. The example does not depend on the standard launcher's settings synchronization.

For another UI, use `axial greeter [options] -- executable arguments…`. The UI must speak [greetd IPC](https://man.archlinux.org/man/greetd-ipc.7.en) and exit after its session request succeeds. Daemonizing also ends Axial. The greeter skips desktop `config.yaml`, saved display positions, keyboard shortcuts, WMC, MCP and Xwayland. The default keyboard is `--layout jp --model jp106`. For a US keyboard, try `--layout us --model pc105`. Select a connector with `--output` and a GPU with `--gpu`.

## Enable RD for the login screen

RD is off by default. The screen can reveal account names and offer power controls. Remote interaction is visible on the physical display. Restrict access to trusted networks and people who may use the physical console. The [usual RD AV1 requirements](remote-desktop.md) apply.

1. Create a dedicated login-screen RD account using the example configuration directory. Give it a password distinct from OS and desktop RD credentials.

   ```sh
   sudo -u greeter env XDG_CONFIG_HOME=/var/lib/axial-greeter/.config /usr/bin/axial-rd-server passwd login
   ```

2. Set `port: 4434` in `/var/lib/axial-greeter/.config/axial/rd.yaml` so the client can remember a separate key. Desktop RD can keep UDP 4433. In the example, change `axial greeter --` to `axial greeter --rd 192.168.1.10 --`, using the actual host address. This applies the next time the greeter starts.
3. Compare the public key SHA-256 with the server log and choose **an existing screen**. Substitute a name from the list in the second command.

   ```sh
   axial-rd-client --port 4434 --list login@192.168.1.10
   axial-rd-client --port 4434 --viewport Axial-1 login@192.168.1.10
   ```

Only the active display can be shared, with one stream at a time including view-only sessions. New screens, camera controls and management commands are unavailable.

| Action | Result |
|---|---|
| Press local keys or buttons during remote control | Inputs stay separate. Press **Esc** on the physical keyboard to disconnect and get a fresh login screen. |
| Send remote input, then disconnect before signing in | The login UI exits to discard any partial credentials. |
| Press a physical key or button without remote control | RD, including viewing, stops before input reaches the UI. Press **Ctrl + Alt + Esc** locally to start a fresh login screen with RD available again. |

For headless testing, combine `--headless 1280x720` with `--rd`. The virtual display ends at login. The usual `axial-session` expects a physical display.

If the RD server fails to start or exits unexpectedly, the physical login screen remains usable. With both `--headless` and `--rd`, Axial exits with an error because the login screen has lost its only input path. Check the greetd log for account, file ownership, port and AV1 errors.
