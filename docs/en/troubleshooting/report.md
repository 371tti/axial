# Bug reports and diagnostic logs

Describe what happened in the [GitHub bug report form](https://github.com/371tti/axial/issues/new?template=bug_report.yml). Logs are optional.

## Attach diagnostics

1. Preview the report with `axial report`. If the login screen reappeared, sign in again first. If Axial cannot start, use a TTY as the same user.
2. Create a file readable only by you. The command will not overwrite an existing file.

   ```sh
   axial report -o axial-report.txt
   ```

3. **Open the saved file and check paths, error messages and backtraces for personal information and secrets.** The exporter replaces your home path with `$HOME`. Remove private details, then attach the file or paste the relevant excerpt in the issue description. Nothing is uploaded automatically.

Avoid posting the entire SDDM session log. It can include output from other apps.

## Find the incident

**Start with the `build=` value under `[Session]` and the reason for the exit.** The `Axial report` header identifies the executable that generated the report. After an upgrade, the affected session may have run an earlier build.

- `[session-error]` gives the reason for a session failure. `[panic]` includes the Rust panic message and backtrace. A successful exit leaves earlier errors intact. Times ending in `Z` are UTC.
- `[Environment]` describes the recorded session. `[Startup]` includes the GPU and display modes. `[Current environment]` describes the system when you ran the command. `see` and `same as` point to identical sections.

Axial keeps the current and previous physical sessions and the latest headless session in `${XDG_STATE_HOME:-$HOME/.local/state}/axial/`. Each backend retains its latest panic and session error separately.

## Example reports

### The startup client failed

Here is the complete output of `axial report` after running `axial --headless 1920x1080 --hz 165 -- /usr/bin/false` with a separate state directory on this PC. The command `/usr/bin/false` always returns status 1. The line `startup client exited with exit status: 1` explains the exit. Axial did not panic in this example.

This machine has two GPUs. The `DRM card1` and `DRM card2` entries under `[Environment]` list detected devices. The `Vulkan` line under `[Startup]` identifies the RTX 4070 SUPER as the rendering GPU. With `backend=headless`, `165000 mHz` means a 165 Hz virtual output.

<details class="custom-block details">
<summary>Full report after the startup client failed</summary>

```log
Axial report 0.3.0 build=961333b58522 generated=2027-01-02T05:16:50.913Z

--- last-headless-session-error.log ---
[Environment]
OS: CachyOS
Kernel: Linux 7.3.9-1-cachyos x86_64
CPU: Intel(R) Core(TM) Ultra 9 285K
Available logical CPUs: 24
RAM: 65074204 kB
XDG session type: wayland
NVIDIA kernel module: 620.85.02
DRM card1: PCI 8086:7D67 driver i915
DRM card2: PCI 10DE:2783 driver nvidia
[Startup]
Xwayland=false RD=false MCP=true capture=true screencopy=false physical_seats=1 agents=0 shaders=2 stats=false stats_csv=false scheduling=Immediate margin_us=100
Vulkan: NVIDIA GeForce RTX 4070 SUPER PCI 10de:2783 API 1.4.357 driver=NVIDIA 620.85.02 (0x9b154080) render=Some((226, 129))
Output 0: 1920x1080 165000 mHz transform=Normal
[Session] axial 0.3.0 build=961333b58522 pid=2194044 started=2027-01-02T05:16:50.692Z backend=headless debug_assertions=true
[session-error] 2027-01-02T05:16:50.902Z thread=main
Available RAM: 27715780 kB
Free swap: 52908980 kB
Load (1/5/15 min): 0.05 0.03 0.02
Process RSS: 175236 kB (peak 175236 kB)
Threads: 8
Open file descriptors: 80
event handler at src/runtime.rs:452:35: startup client exited with exit status: 1

--- last-headless.log ---
[Environment] see last-headless-session-error.log
[Startup] see last-headless-session-error.log
[Session] see last-headless-session-error.log

[Current environment] same as last-headless-session-error.log
```

</details>

### No saved diagnostics

Here is the complete report from the same PC using the usual state directory. `No saved Axial diagnostics.` means only the current environment is available. **This cannot tell you whether Axial crashed.** [Check the system logs](problems.md#no-log-after-an-exit).

<details class="custom-block details">
<summary>Full report without saved diagnostics</summary>

```log
Axial report 0.3.0 build=961333b58522 generated=2027-01-02T05:16:31.981Z
No saved Axial diagnostics.

[Current environment]
OS: CachyOS
Kernel: Linux 7.3.9-1-cachyos x86_64
CPU: Intel(R) Core(TM) Ultra 9 285K
Available logical CPUs: 24
RAM: 65074204 kB
XDG session type: wayland
NVIDIA kernel module: 620.85.02
DRM card1: PCI 8086:7D67 driver i915
DRM card2: PCI 10DE:2783 driver nvidia

```

</details>

[Troubleshoot by symptom](problems.md) · [Known issues](../../../todo.md)
