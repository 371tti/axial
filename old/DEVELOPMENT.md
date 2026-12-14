# Axial development

Axial uses Smithay for Wayland, DRM, libseat, libinput and udev. Vulkan direct display and `slangc` are required; the Slang compute shader is compiled to SPIR-V during the Cargo build.

Build from the normal desktop session:

```sh
cargo build
```

Start Axial from a logged-in TTY numbered 3 or higher. Its Wayland socket is `wayland-axial-$XDG_VTNR` by default. Start clients from another shell on that TTY with, for example:

```sh
WAYLAND_DISPLAY=wayland-axial-3 alacritty
```

Set `AXIAL_GRID=WIDTHxHEIGHT` to change the workspace cell size. The default is `120x135`. `AXIAL_WAYLAND_DISPLAY` overrides the Wayland socket name.

Outputs are arranged left to right by default. Set `AXIAL_OUTPUT_LAYOUT` to configure connector positions and rotation. Each entry is `CONNECTOR=X,Y,ROTATION`, entries are separated by semicolons, and rotation is `0`, `90`, `180`, or `270` degrees. For example:

```sh
AXIAL_OUTPUT_LAYOUT='DP-6=0,0,90;DP-5=2160,1680,0' target/debug/axial
```

## Workarounds

Known hardware and driver limitations, confirmed symptoms, and temporary mitigations are tracked in [docs/workarounds.md](docs/workarounds.md).

For the NVIDIA DSC/bandwidth issue, run the diagnostic script from TTY3. It caps every Vulkan display mode at 30 Hz, records the kernel and NVIDIA driver details, and saves Axial output plus the kernel log to a timestamped file under `test-logs/`:

```sh
./test.sh
```

Exit with Ctrl+Alt+Esc. If that key chord does not reach Axial, switch to another TTY and run `pkill -TERM -x axial` for a clean shutdown.

Axial selects the highest-resolution available mode at or below the cap, then the highest refresh rate for that resolution. Startup fails if an output has no mode at or below 30 Hz. Check the selected `mode=...@...mHz` in the log and record which artifacts remain. The current 30 Hz run still showed lower-screen noise, so this cap is not a verified complete fix.

## Computer-use socket

Each local connection to the agent socket gets its own Wayland seat and independent keyboard and pointer focus. The socket defaults to `$XDG_RUNTIME_DIR/axial-agent-$XDG_VTNR.sock` with owner-only permissions. Set `AXIAL_AGENT_SOCKET` to override its path.

The server's first response is `OK ID`; the corresponding Wayland seat is named `axial-agent-ID`.

Send one command per line; each command receives an `OK` or `ERR` response:

```text
windows
focus 1
key 30 down
key 30 up
motion 12 -4
button 272 down
button 272 up
scroll 1
```

`windows` returns stable window IDs. `key` takes a Linux evdev key code. `button` takes a Linux input button code. `motion` uses relative logical pixels, and `scroll` uses vertical wheel steps. Choose a window before sending input. Multiple connections keep separate seats and focus.

Ctrl+Alt+F1–F12 switches virtual terminals. Ctrl+Alt+Esc, SIGINT, or SIGTERM exits cleanly. A compositor process releases libinput and its Vulkan displays while its VT is inactive and reacquires them on return.

Press F12 to toggle the full-screen rendering diagnostic on every output. The top, right, bottom, and left edges are red, green, blue, and yellow; each corner has its own color, and the white center arrow points to the top. The pattern is written directly from compute shader pixel coordinates, bypassing window and workspace composition so rotations or mirrors in the display path are visible.
