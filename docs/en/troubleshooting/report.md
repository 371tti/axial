# Bug reports and diagnostic logs

The [GitHub bug report form](https://github.com/371tti/axial/issues/new?template=bug_report.yml) requires only **steps to reproduce** and **expected and actual behavior**. You can file a report without logs.

## Attach diagnostics

1. Preview the report with `axial report`. If the login screen reappeared, sign in again first. If Axial cannot start, use a TTY as the same user.
2. Create a file readable only by you. The command will not overwrite an existing file.

   ```sh
   axial report -o axial-report.txt
   ```

3. **Open the saved file and check paths, error messages and backtraces for personal information and secrets.** The exporter replaces your home path with `$HOME`. Remove private details, then attach the file or paste the relevant excerpt in **Optional diagnostics**. Nothing is uploaded automatically.

Avoid posting the entire SDDM session log. It can include output from other apps.

Include your time zone with the incident time. Under **Additional environment details**, add only missing information such as the affected seat (local, RD or MCP). Without a log, include the output of `axial --version`, OS, GPU and driver, resolution and refresh rate if available.

## Find the incident

In this excerpt, a client launched in a headless session exited with status 1.

```text
--- last-headless-session-error.log ---
[Startup]
Output 0: 1920x1080 165000 mHz transform=Normal
[session-error] 2027-01-02T03:46:13.692Z thread=main
Threads: 8
Open file descriptors: 80
event handler at src/runtime.rs:452:35: startup client exited with exit status: 1
```

- Look for the session failure under `[session-error]` or the Rust panic message and backtrace under `[panic]`. A successful session leaves previous errors intact. Match the incident time to the log. Times ending in `Z` are UTC.
- `[Environment]` describes the recorded session’s OS, kernel, CPU, memory and GPUs. `[Startup]` includes the Vulkan driver and display modes. `[Session]` lists recent events. `[Current environment]` describes the system when you ran the command. Repeated sections refer to the first copy.

Axial keeps the current and previous physical sessions and the latest headless session in `${XDG_STATE_HOME:-$HOME/.local/state}/axial/`. Each backend retains its latest panic and session error separately.

[If the log is missing](problems.md#unexpected-exit) · [Known issues](../../../todo.md)
