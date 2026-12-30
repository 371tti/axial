# Login screen and pre-login RD

[日本語](../../jp/integrations/greeter.md) · [Contents](../index.md)

**Experimental**. greetd starts `axial greeter` under its own user and `axial-session` separately after login. Pre-login RD controls only the authentication screen. Signing into the OS ends the connection. Reconnect through the [user's RD server](rd.md) for the desktop.

## greetd and DMS Greeter

Installing Axial alone leaves your display manager unchanged. Keep a recovery TTY available and avoid running two display managers on the same VT.

1. Install greetd, DMS Greeter and Axial. Check that `/usr/share/wayland-sessions/axial.desktop` contains `Exec=/usr/bin/axial-session`.
2. Use a dedicated non-root account such as `greeter`. Create its storage with `sudo install -d -m 700 -o greeter /var/lib/axial-greeter`. The session needs `GREETD_SOCK` from greetd, its own private `XDG_RUNTIME_DIR` (0700) and device access through libseat for physical displays.
3. Adapt `[default_session]` from the [example](../../../examples/greetd.toml) in `/etc/greetd/config.toml`, matching the user and executable paths. Keep existing VT and service conflict settings. First test login to **Axial** without RD and check that logout returns to the greeter.

The example uses the DMS Greeter 2.2.2 preview command `dms-greeter run`. Session start requests were verified with a mock greetd. PAM authentication and VT switching on hardware remain unverified. For another UI, use `axial greeter [options] -- executable arguments…`. The UI must run in the foreground, communicate with greetd and exit after session startup is accepted. Its exit also ends Axial.

Normal settings, shortcuts, WMC, MCP and Xwayland are unavailable. The default keyboard is `--layout jp --model jp106`. Use `--layout us --model pc105` for US English. Select a connector with `--output` and GPU with `--gpu`.

## Share the login screen

RD is off by default. Remote actions are visible locally and may include power controls. Limit access to trusted operators. The same [AV1 requirements](rd.md) apply.

1. Register a dedicated RD password distinct from both OS and desktop RD passwords.

   ```sh
   sudo -u greeter env XDG_CONFIG_HOME=/var/lib/axial-greeter/.config /usr/bin/axial-rd-server passwd login
   ```

2. Separate saved keys by setting `port: 4434` in `/var/lib/axial-greeter/.config/axial/rd.yaml`. Change `axial greeter --` in the example to `axial greeter --rd 192.168.1.10 --` using the host's listening address.
3. After the next launch, compare the SHA-256 with the server log and select an existing display from the list.

   ```sh
   axial-rd-client --port 4434 --list login@192.168.1.10
   axial-rd-client --port 4434 --viewport Axial-1 login@192.168.1.10
   ```

Only one connection is allowed, including view-only access. New displays, camera changes and management commands are unavailable.

- During remote control, local input stays separate. Press **Esc** locally to disconnect and recreate the greeter. Disconnecting after remote input without logging in ends the login screen to clear the fields.
- Without remote control, a local key or button stops RD, including any viewer, before reaching the UI. Press **Ctrl + Alt + Esc** locally to restart.
- Add `--headless 1280x720` to `--rd` for a test without a monitor. The display ends at login. If RD fails to start or exits unexpectedly, physical login remains available and headless mode exits with an error. Check greetd logs for configuration ownership, account, port and AV1 issues.
