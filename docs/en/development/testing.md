# Automated tests and hardware checks

[日本語](../../jp/development/testing.md) · [Contents](../index.md)

Add rustfmt and Clippy to your [build environment](contributing.md). Run commands from the repository root. GPU checks and cases need a Vulkan GPU. Cases also require PyYAML (`python-yaml` on Arch).

## Choose a check

```sh
./test.sh basic
./test.sh basic --gpu
./test.sh case --list
./test.sh case explicit-sync shm-damage
./test.sh case --failed
```

`basic` runs Python aggregation tests, formatting checks, Clippy and workspace tests. `--gpu` adds offscreen rendering, runtime, renderer replay and Control checks. Omit names from `case` to run every case. `all` runs `basic --gpu`, `case` and [benchmarks](performance.md) in order. These suites leave physical displays alone.

| Changed area | Example [cases](../../../tests/cases/) | Check for |
|---|---|---|
| Buffers and synchronization | `explicit-sync`, `shm-damage`, `shm-reveal` | Early release across outputs or reuse, missing pixels after reveal |
| Input and UI | `seat-isolation`, `owned-layer`, `wmc`, `live-config` | Input leaking across seats, state after failed reload |
| Integrations | `mcp-session`, `mcp-share`, `mcp-text`, `xwayland`, `global-shortcuts` | Permissions, cleanup on disconnect, text delivery and clipboard isolation |

Each run replaces `target/verification/<suite>/report.json`. Inspect `<name>/run.log` alongside it and rerun previous failures with `case --failed`. `FAIL`, `ERROR` and `TIMEOUT` give a nonzero exit code. `SKIP` leaves a check unverified. For example, `explicit-sync` requires a GPU exposing `linux-drm-syncobj-v1`.

## Test API

This example shortens [seat-isolation](../../../tests/cases/seat-isolation/test.py). Define the environment in `tests/cases/shared-camera/session.yaml`. Require `headless` and optionally specify `seats`, `hz`, `gpu`, `timeout` (seconds, default 30) and `env` (string pairs).

```yaml
headless: 640x384
seats: [alice, bob]
timeout: 15
```

Put the check in `test.py` alongside it and run `./test.sh case shared-camera`. It detects both accidental sharing of pointers and failure to share zoom.

```python
def test(axial):
    alice, bob = axial.seat("alice"), axial.seat("bob")
    alice.command("move 42 64")
    bob.command("attach alice")
    bob.command("move 200 100")
    bob.command("zoom 0.5")
    assert alice.info().zoom == 0.5
    assert alice.info().pointer == (42, 64)
    assert bob.info().pointer == (200, 100)
```

The [test API](../../../tools/headless.py) runs with your privileges using a temporary HOME and private Wayland socket. Run only trusted cases. `test(axial)` must use assertions and return `None`.

- An adjacent `config.yaml` is copied to `axial.config`. Omission selects `ime: inherit`. Launch apps with `axial.launch(...)` and wait for a condition with `axial.wait_until(lambda: ...)`.
- `axial.seat(name)` connects through [Control](../api/control.md). Include `seat0` in `seats` for primary input. On additional seats, `windows()`, `viewports()` and `wmc(command)` return decoded JSON. `capture()` returns `width`, `height`, `frame_id` and BGRA8 `pixels`.

To try this manually, install GTK 4.8 or newer and PyGObject and run `python3 tools/viewport.py --claim alice` inside Axial. **Create** a viewport, preview it with **Select** and use **Attach** for input. Connect another terminal with `--claim bob` to the same viewport. **Detach** both before using **Destroy**.

## GPU and physical displays

Choose the actual card and connector with `--list-gpus`. Without switching displays, `--probe` checks rendering and readback of two GBM buffers and their DRM registration metadata. To test another GPU add `--gpu /dev/dri/renderD128` and check the log for `DRM PRIME` or `GPU copy`.

```sh
target/debug/axial --list-gpus
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60
```

For atomic commits, page flips and physical output, log into another TTY as a regular user. This example stops after 120 seconds. Exit early with **Ctrl + Alt + Esc**. For a short logged run use `./test.sh display DP-5 60 30`.

```sh
target/debug/axial --config ./config.yaml --output DP-5 --hz 60 --duration 120
```

- Open two terminals. Compare visible and clickable positions after [swapping](../controls/swap.md) back and forth, zooming and repeated resizing. Final rectangles should match with animation on or off, with no stale pixels or unresolved Vulkan validation errors.
- On [multiple outputs](../configuration/displays.md) with different refresh rates, play video on one and type on another. Check display, input and pointer boundaries after reverting and confirming layout changes, hotplug and VT return.
- Check that [locking](../integrations/sharing.md) stops physical display sharing and keeps independent displays connected. Test [RD](../integrations/rd.md) video and input on the target hardware. Verify disconnection releases pressed keys and makes the spare seat reusable.
