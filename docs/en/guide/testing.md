# Verifying Rendering and Input Behavior

[日本語](../../jp/guide/testing.md) · [User Guide](../guide.md) · [Architecture](../architecture.md)

[Automated checks](#automated-verification) · [Test API](#adding-a-case) · [Benchmarks](#comparing-performance) · [Offscreen checks](#verification-without-switching-the-screen) · [TTY checks](#display-verification-from-a-tty)

Choose checks for the part you changed. Headless tests can compare composited pixels. Physical output and VT recovery require [hardware checks](../../../todo.md#実機確認待ち).

## Development branches and releases

Develop on `dev` and push to `dev`. Branch from `dev` and target it in pull requests. Only CI updates `master`, which feeds the `axial-git` package.

1. [Build verification](../../../.github/workflows/dev.yml) builds and tests the workspace on Arch Linux and builds the Windows RD client. Pull requests stop here.
2. After a push to `dev`, if both checks pass and the tested commit is still the tip of `dev`, CI fast-forwards `master` to that exact commit. If the branches have diverged, integrate the changes from `master` into `dev` and run the checks again.
3. [Release Axial](../../../.github/workflows/release.yml) checks `version` under `[workspace.package]` in the root `Cargo.toml` on `master`. An existing GitHub Release for that version keeps its original assets. To publish new binaries, update this value and `Cargo.lock` on `dev`. All crates inherit this version.

Linux and Windows binaries from GitHub Releases require an **x86-64-v3** CPU. To reproduce the release optimization settings, run this before building or running `./test.sh bench`.

```sh
export CARGO_ENCODED_RUSTFLAGS=-Ctarget-cpu=x86-64-v3
export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
```

## Building the compositor and UI

From the repository root, build `axial` and `axial-ui` into the same directory. WMC, Settings and Info require both binaries.

```bash
python3 packaging/cargo.py build --locked
```

Run `cargo build --locked -p axial-ui` for UI-only changes. Rebuild both binaries after changing shared settings types or command parsing.

## Automated verification

Run from the repository root with the usual build dependencies and Python 3. Cases and benchmarks also need PyYAML (`python-yaml` on Arch Linux) and a Vulkan GPU. The window resize case and zoom benchmark skip when Zenity is unavailable.

```bash
./test.sh basic                  # Benchmark aggregation, fmt, Clippy, cargo test
./test.sh basic --gpu            # + offscreen, runtime, control
./test.sh case --list
./test.sh case                   # All cases
./test.sh case live-config seat-isolation owned-layer
./test.sh case --failed
./test.sh bench                  # Release build
./test.sh bench --save target/before
./test.sh bench --compare target/before
./test.sh all                    # basic --gpu, case, bench
```

Even `all` leaves physical displays alone. Physical output and hardware-specific AV1 tests run separately.
Find results in `target/verification/<basic|case|bench>/report.json` and individual logs in `<name>/run.log` next to the report. Setting `CARGO_TARGET_DIR` also changes the output location. Each run replaces its suite's report. Use `--failed` to repeat failures from the previous run. A `FAIL`, `ERROR` or `TIMEOUT` yields a nonzero exit code. `SKIP` indicates an unverified case.

### Selecting regression tests

Pass one or more names, for example `./test.sh case explicit-sync shm-damage`. Each case runs in a separate headless session in a temporary directory. MCP cases use stdio to talk to `axial-mcp` from the same build.

| Case | What it checks |
| --- | --- |
| `cursor-session` | Capture a dedicated seat’s cursor. Check the initial position and hotspot, an ARGB8888 image with a transparent background, position-only updates on movement, leave on detach and cancellation of a pending frame |
| `explicit-sync` | Delayed acquire, capture from two views, reattaching the same DMA-BUF, and each release point on surface destruction and disconnect |
| `shm-damage` | Per-Viewport border colors, live changes to corner radius and custom borders, frame callback progress, single-pixel updates at negative World coordinates, opposite corners updated in both coordinate spaces in one commit, alternating two padded SHM buffers and waiting for release |
| `mcp-session` | Cleanup on finish and idle expiry, seat reuse in the same process and rejection of stale observation IDs |
| `mcp-size` | PNG dimensions and pointer coordinates at all four corners in landscape and portrait 4K and at odd dimensions, rejection of oversized requests |
| `mcp-share` | Read-only sharing without spare seats, idle waits and updates after pan and zoom |
| `mcp-text` | Unicode and newline delivery to a seat with an enabled `text-input-v3` field |
| `mcp-gtk` | First click and drag while zoomed out in GTK 4, continuous motion at normal zoom, camera adjustment after release |
| `live-config` | Deferral while Mod is held, reporting settings requiring a restart, and preserving the displayed grid after a shader compilation failure |
| `global-shortcuts` | Caller identity, simultaneous holds, seat pool reuse, live revocation and dialog cancellation with a real portal on a private bus. Requires D-Bus, PyGObject and `xdg-desktop-portal` with host registration |
| `seat-isolation` | Independent pointers and focus recovery on a shared viewport, adding and removing physical seats, and keeping an active connection when the reserve is full |
| `xwayland` | Clicks and keys on two Seats, size hints, fullscreen, minimize and remap, submenus, large PNG transfers and isolation from another Seat, Japanese text and PRIMARY transfers with Wayland, and Wayland input after Xwayland exits. Requires Xwayland, GTK 3 and PyGObject |
| `owned-layer` | Only the launching Seat can type into and dismiss WMC when two Seats share a Viewport |
| `wmc` | Text input, command and PID completion, preview, execution and history editing on an independent Seat |

`explicit-sync` skips when the selected GPU does not expose `linux-drm-syncobj-v1`. `mcp-gtk` skips when GTK 4 or PyGObject is unavailable. Check physical output, VT resume and individual application IME support separately.

### Adding a case

Place the following two files in `tests/cases/<name>/`. Add an optional Axial `config.yaml` there to replace the default test configuration of `ime: inherit`.

Use `session.yaml` for the environment only. It requires `headless`. Optional fields are `hz`, `gpu`, `seats`, `timeout` (seconds, default 30) and `env` (string pairs).

```yaml
headless: 1280x720
seats: [alice]
timeout: 15
env:
  GDK_BACKEND: wayland
```

Write actions and assertions in `test.py`.

```python
def test(axial):
    alice = axial.seat("alice")
    alice.command("move 120 100")
    assert alice.info().pointer == (120, 100)
```

The [test API](../../../tools/headless.py) connects to the [seat control socket](../api/control.md). Each test has a temporary HOME and private Wayland socket. Only run trusted scripts, as they have your user privileges.

| Call | Result or purpose |
|---|---|
| `axial.launch(...)` / `axial.wait_until(lambda: ...)` | Launch a client and wait for a condition such as a window appearing. `axial.config` points to the working copy. |
| `axial.seat("alice")` | Connect to a seat declared in `session.yaml`. Include `seat0` in `seats` for input on the primary viewport. |
| `alice.command("move 120 100")` / `alice.info()` | Send input and check viewport dimensions, pointer position, camera origin, zoom and focus. |
| `alice.windows()` / `alice.viewports()` / `alice.wmc("move #1")` | Query windows or viewports and run WMC on an additional seat. Returns decoded JSON. |
| `alice.capture()` | Read a [frame and its ID](../../../tools/axial_socket.py). `pixels` contains top-left-first BGRA8 data with `width × 4` bytes per row. |

### Comparing performance

Use the same layout under `tests/benchmarks/<name>/`. Only submissions during `test(axial)` after the optional `warmup(axial)` count. The runner keeps the entire `trace.csv` and the measurement window in `interval.json`. For each Viewport it reports submissions and physical PageFlips within the interval, plus sample counts, totals and nearest-rank p95 per metric. GPU times follow submission time even when work finishes later. Unavailable metrics have zero samples and omit totals and percentiles. Measured zeroes count as samples. With no submissions, flips or inspections, `views` is empty.

`./test.sh bench zoom` shows a fixed text sample in Zenity at 1280×720 and cycles from native size to half size and back once per second. It measures three seconds after a one-second warm-up.

`./test.sh bench damage-single damage-rows damage-square damage-dense damage-sparse damage-callbacks` compares one row, two distant rows, a 4×4 grid of 16 updates, 64 dense or scattered updates and frame callbacks alone over 120 iterations after warm-up.

Run `./test.sh bench damage-single damage-occluded damage-sparse damage-overlap` to compare the same updates with and without a covering window. `damage-occluded` hides the entire row update. `damage-overlap` covers the right half of the scattered updates with a rounded window. Check GPU uploads (`upload_bytes`) and CPU copies from SHM (`shm_bytes`) separately.

`./test.sh bench capture-rows` shares two distant rows. It checks that no fresh frame arrives while idle, then measures 60 captures starting with the first update after idle. Select `shm` (default), `dmabuf` (transfer only) or `av1` (transfer and encode) with `AXIAL_TEST_CAPTURE` in [session.yaml](../../../tests/benchmarks/capture-rows/session.yaml). Both DMA-BUF modes initialize the RD Vulkan Video encoder. No network connection is required.

GPU p95 on the `Capture` line covers entire submissions containing a copy, including composition. For AV1, `encode_ns` in `run.log` sums the elapsed time of 60 encoder calls.

`--save` stores the report and raw data in a new directory. `--compare` reports current minus saved values when the CPU, GPU, driver, scenario files, loop count and set of meters match. JSON times are in ns. A pass means measurement succeeded.

When all selected cases pass, the runner writes `totals.json` beside `report.json`. With `--compare`, it also sums only the selected cases from the baseline. Startup and warm-up are excluded. For each meter, mean watts equal total joules divided by that meter's total measured seconds. Meters may overlap, so their readings stay separate. CPU usage uses total CPU time divided by total elapsed time.

#### Measuring power and latency separately

Every `./test.sh bench` run reads the [Axial process CPU clock](https://man7.org/linux/man-pages/man3/clock_getcpuclockid.3.html) at the interval boundaries. `cpu_ns` sums Axial's threads and excludes the Python runner and test clients. `cpu_percent` divides CPU time by wall time. One fully occupied logical CPU is 100% and parallel work can exceed 100%. Deltas are in percentage points (pp).

```sh
./test.sh bench idle damage-dense --energy nvidia:0 --loops 15 --save target/before-power
./test.sh bench idle damage-dense --energy nvidia:0 --loops 15 --compare target/before-power
```

`--loops` repeats the workload in the same session after one warm-up and measures one continuous interval. The default is one iteration. Omit `--energy` to leave the meters untouched. Repeat `--energy` to measure CPU package and GPU energy during the same run. The following example assumes `name` is `package-0` and the current user can read `energy_uj`. Omit any inaccessible meter. The benchmark never estimates energy from CPU time.

```sh
cat /sys/class/powercap/intel-rapl:0/name
./test.sh bench damage-rows damage-sparse --loops 15 \
  --energy /sys/class/powercap/intel-rapl:0/energy_uj --energy nvidia:0
```

| Example | Scope |
|---|---|
| `nvidia:0` | All of GPU 0 in [NVML](https://docs.nvidia.com/deploy/nvml-api/620/api/group__nvmlDeviceQueries.html). Records the UUID. Check the index against the rendering GPU on multi-GPU hosts |
| `/sys/class/powercap/intel-rapl:0/energy_uj` | One [powercap](https://www.kernel.org/doc/html/latest/power/powercap/powercap.html) zone. Check the adjacent `name` file |
| `/sys/class/hwmon/hwmon2/energy1_input` | The selected [hwmon](https://docs.kernel.org/hwmon/sysfs-interface.html) sensor |
| `/sys/class/power_supply/BAT0/energy_now` | Estimated energy supplied by a discharging [battery](https://docs.kernel.org/power/power_supply_class.html). Keep it as the sole power source throughout the run |

- **Energy** — The runner reads the counter only at the two boundaries and saves monotonic timestamps and values in µJ alongside CPU time in `interval.json`. Remaining battery energy is negated. For each meter under `metrics.energy`, `joules` is the difference and `mean_watts` divides it by the seconds between readings. Unavailable, stalled and decreasing counters fail the measurement. Extend the interval for coarse counters.
- **Latency** — `completion_ns` runs from submission to CPU observation of GPU completion. `presentation_ns` runs from submission to physical PageFlip and is unavailable headless. Neither measures input-to-display latency.
- **Processing and work** — Compare CPU recording time, GPU execution time, uploads, pixels redrawn and draw calls. Evaluate energy and latency with their own measurements.

Repeat in alternating order under the same conditions. Compare J for equal work and mean W at idle. Other applications contribute to package and GPU energy readings. Keep scopes separate. Record the conditions and decision for each change in the [optimization notes](../damage-benchmarks.md).

For a running session, open [WMC](controls.md#wmc) and enter `info stats`. The panel contributes its own redraws. Close it before comparative measurements. The `submit_ns` field in `--stats-csv` measures elapsed time inside `vkQueueSubmit2`. A dedicated thread writes batches to disk and drains the last one at shutdown. If the queue fills up, the trace ends without an `end` marker and the report rejects it.

**Rendering statistics** can be shown at the top left of each Viewport with `./run.sh --stats -- alacritty`. They include IDs and counts for recent composited frames and physical PageFlips, CPU and GPU time, and redraw reasons. Physical presentation time is `N/A` for headless and virtual displays. Rendering does not continue just to collect statistics while idle.

**Damage overlay** — On a physical display, press **Mod + /**, enter `debug damage` and press **Enter**. Repeat to turn it off. Light blue shows changes since the previous displayed frame. Orange outlines show the normal redraw area, including buffer reuse and blur. The last marks stay visible while idle.

Print Screen (grim) includes the displayed marks unless the screenshot shares a readback with a stream. Turn the overlay off before measuring performance because drawing and clearing it adds work.

**Benchmarks** use `--stats-csv run.csv` instead of `--stats`. Existing files are never overwritten. Repeat the same actions in a release build, exclude warm-up and compare each Viewport and action separately. Record the Vulkan device, driver and selection reason from stderr, plus the DRM card and connector for physical outputs.

Count rows by `event` over intervals of `at_ns` (monotonic clock). Intervals between `start` and `end` without events count as zero. No timer is scheduled for measurement. Empty fields are unavailable or inapplicable.

- A `wake` row represents one event loop dispatch. The `wake` bitmask combines Wayland 1, input 2, DRM 4, control 8, elapsed deadline 16, GPU notification 32 and system 64. This includes initial and zero-timeout dispatches, so counts can differ from CPU wakeups.
- Join `submit`, `gpu` and `flip` on `frame`. Their timestamps mark submission, processing GPU completion and physical PageFlip respectively. Window captures have a `window-ID` value in `viewport`.
- `layout_ns`, `list_ns` and `record_ns` are CPU timings and `gpu_ns` is GPU time. `redraw_pixels` counts composited pixels. `full_redraw` identifies first use or invalidation, damage, transition, shader or blur. `upload_bytes` counts staging transfers and `copy_bytes` counts capture copies.
- `scanout_copy_bytes` counts bytes explicitly copied by the GPU for display. It is zero for local and PRIME direct rendering. It does not measure bus traffic.
- Each `flip` records the display’s `refresh_millihz`. The `over_interval_total` count indicates how often submission to page flip took longer than one refresh interval. This is an estimate of delay, not a direct measurement of missed deadlines.
- `inspect` records layout and draw-list preparation for update checks that the rendering path did not consume. `inspect_*_samples` and `inspect_*_total` keep these costs separate from submissions.
- `shm` records CPU copies at commit. `shm_bytes` counts each copy once, including content replaced before submission. `damage_rects` counts changes before merging in the composition layers, `redraw_rects` counts final redraw regions and `draw_calls` counts draw commands.
- The `reasons` bitmask combines Surface 1, WM 2, cursor 4, animation 8, callback 16, capture 32 and output changes 64.

## Verification Without Switching the Screen

To keep using your desktop, run `./run.sh --headless 1280x720 --duration 30 --agent seat0` from the repository. Nothing appears on your monitors. You have 30 seconds to capture the viewport and send input through the [socket](../api/control.md).

Headless uses the first compatible Vulkan GPU. To compare GPUs, specify `--headless 1280x720 --gpu /dev/dri/renderD128`. For physical output tests, select the display card with `--probe` and the rendering device with `--gpu`. The probe ignores the configuration file.

The following checks use Vulkan Validation Layers and `XDG_RUNTIME_DIR`, which is set at login.

```bash
cargo build --workspace --locked
cargo test --workspace --locked
export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
export VK_LAYER_VALIDATE_SYNC=1
cargo run --locked -p axial-renderer --example offscreen
cargo test --workspace --locked -- --ignored --nocapture
grep -H '^connected$' /sys/class/drm/card*-*/status
target/debug/axial --list-gpus
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60
target/debug/axial --probe /dev/dri/card2 --output DP-5 --hz 60 --gpu /dev/dri/renderD128
```

`offscreen` compares color, transparency, and draw order in a 4K image, as well as the four edges of rectangles during interpolation and grid positions. It also alternates between two targets and compares every pixel of partial and full repaints at all four rotations. It alternates cursor modes and checks cursor erasure and full transfer bounds after history expires. `same_size_viewports` switches between sources with identical dimensions. It checks for zero repainted pixels on return and a full repaint after resizing. `shm_tree` runs a real client on a dedicated socket and verifies synchronized subsurfaces, reattachment, rendering and input coordinates during animation, and frame notifications. The test side signals only PageFlip completion. `control` uses headless mode to verify primary-screen read restrictions, independence of images and operations per Seat, and release of keys and buttons on reconnect.

`--probe` allocates two display buffers with GBM, imports them into Vulkan as DMA-BUFs, and renders to them. It draws asymmetric rectangles in different colors to each reacquired buffer, reads them back, and compares every pixel. It also registers the same two buffers with DRM and checks the format, dimensions, modifier, pitch, and offset returned by the kernel. It does not change the mode or display anything on screen. Replace `card2` and `DP-5` with the names from `--list-gpus`. To test cross-GPU output, also substitute your render node for `renderD128` and look for `DRM PRIME` (direct rendering) or `GPU copy` in the log. The latter also maps and verifies the destination display buffers. Check atomic commits, page flips and the physical image separately from a TTY.

## Display Verification from a TTY

Log in on another TTY and launch as a regular user from the repository root. This example loads the repository's configuration directly and exits automatically after 120 seconds.

```bash
target/debug/axial --config ./config.yaml --output DP-5 --hz 60 --duration 120
```

For a mixed-card setup, substitute the connectors from `--list-gpus` and supported refresh rates. Play video on one display while typing on the other. Check cable reconnection, VT resume and screen sharing. Add `--gpu` to compare specific render GPUs.

```bash
target/debug/axial --config ./config.yaml --output card1-eDP-1 --hz 60 \
  --secondary card2-DP-1 120 1920 0 --stats-csv displays.csv --duration 120
```

Press **Home + Enter** to open a terminal. The default terminal is Konsole. Axial continues running after **Mod + Q** closes the terminal. Press **Ctrl + Alt + Esc** to exit Axial. If `--config` is omitted, the user's configuration is used. If `--duration` is omitted, there is no time limit.

To run a 30-second test with a log, run `./test.sh display DP-5 60 30`. Set the connector name and Hz for the actual device. The log path is printed at startup.

To test resizing, launch Zenity's text viewer as follows. Axial also exits when the client specified after `--` is closed.

```bash
GDK_BACKEND=wayland target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- \
  zenity --text-info --filename=docs/en/guide.md --width=800 --height=600
```

### Manually Checking Animation

1. Place the cursor near a screen edge and press Mod. The view should shrink about the center, leaving equal margins on opposite sides of the normal viewport outline.
2. Keep the cursor near the edge and scroll in both directions. Check that the point at the center of the screen stays fixed and the normal viewport outline stays centered.
3. Move with Mod + arrow keys, then release Mod and confirm that the view returns to 100% at the destination.
4. Hold Mod + Alt and move the mouse slowly left and right. Confirm that only one edge moves at each grid line. Also confirm there is no second jump when releasing the buttons.

Check the defaults for the Mod key and grid with `--print-config`. Add `--mod capslock --grid 64x48` before `--`, or set the `AXIAL_MOD` and `AXIAL_GRID` environment variables. Command-line settings take precedence. Key names can be `super`, `leftsuper`, `rightsuper`, `home`, `capslock`, or a numeric Linux evdev keycode (for example, `102` is Home). Before using Home as Mod, [change one of the terminal shortcuts](settings.md#shortcuts) to avoid a conflict.

### Checking layout and scheduling previews

1. Connect two displays. In [Arrange displays](settings.md#multiple-physical-outputs), rotate one display, move it and select **Apply**. Wait 15 seconds and check both orientations, the shared edge for pointer movement and panel placement.
2. Check restoration with **Revert** and by closing Settings during a preview. Repeat with **Keep changes** and verify the saved layout after reconnecting and restarting.
3. In [Scheduling](settings.md#scheduling), change the frame margin and sync priority. Check that `config.yaml` stays unchanged during the preview and after cancellation. Confirm to save. GPU and refresh rate changes must wait for a restart.

### Checking force quit and notifications

Open an empty test window in a process separate from your work. Since **Mod + Q** immediately requests a normal close, temporarily set `shortcuts.force_close` to `Mod+Shift+Q` to test the hold separately.

1. Tap **Mod + Shift + Q**. The window should stay open.
2. Hold the shortcut until **Hold 5s to force quit** appears. Release it within five seconds. The notification should disappear and the application should still respond.
3. Hold the shortcut again and check that the process exits five seconds after the warning. Release the keys and restore the original binding.

### Checking with Two Windows

In the example below, click one window and move the mouse with Mod + Ctrl to confirm that only the selected window stays on screen. Then hold Alt as well to try resizing.

```bash
GDK_BACKEND=wayland target/debug/axial \
  --output DP-5 --hz 60 --duration 120 -- sh -c '
    zenity --text-info --filename=docs/en/guide.md --width=800 --height=600 &
    zenity --text-info --filename=docs/en/architecture.md --width=640 --height=480
    wait'
```

Move Zenity from the top left to the center, right edge, and bottom right. Check that no fragment of another screen appears in the background and that windows and the pointer are not clipped along the way. Also check resizing, click position, and behavior while idle and when the animation ends. With two displays connected, change `--output` and test each one separately. To compare `--hz 30` and `--hz 60`, use the same output. Refresh rate alone does not indicate whether DSC is in use.

## If the 4K Display Appears as Horizontal Bands

On an RTX 4070 SUPER, directly passing a Vulkan-allocated image to KMS caused corruption outside the top-left region on the physical display, even though every pixel matched on the GPU. Following a [similar Gamescope report](https://github.com/ValveSoftware/gamescope/issues/2309), Axial uses GBM with `SCANOUT | RENDERING` when the same GPU renders and drives the display. Check the two `GBM scanout` lines in the startup log for the layout and byte count used. Verifying the physical display requires the TTY procedure above.
