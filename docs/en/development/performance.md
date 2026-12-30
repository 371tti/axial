# Read frame statistics and compare builds

[日本語](../../jp/development/performance.md) · [Contents](../index.md)

Open `info stats` in [WMC](../controls/wmc.md) for lifetime totals followed by roughly one-second intervals. To measure an idle view, open the panel elsewhere and press Tab after `info stats viewport:`.

| Field | Calculation | Interpretation |
|---|---|---|
| FPS | Completed compositions / elapsed seconds | Includes captures. Zero can mean idle |
| Host time per frame | Mean elapsed layout, draw list, recording and submission time | Includes time waiting |
| GPU | Mean and p95 for timestamped frames | Missing samples are excluded. `—` means unavailable |
| Redrawn | Mean fraction of submitted area redrawn per frame | Draw count is a mean. Reuse counts and transfer bytes are interval totals |
| Viewport totals | Submissions, completions, physical presentations and discards since creation | A canceled presentation after completion counts in both columns |

PageFlip confirms physical presentation. The remote device’s display time is unknown. `--stats` keeps its last reading while idle because the overlay alone requests no frames. Pass a new file to `--stats-csv FILE` and join events by Viewport ID and Frame ID.

## Compare revisions

```sh
./test.sh bench --list
./test.sh bench idle damage-dense --loops 15 --save target/before
# Switch to the candidate revision.
./test.sh bench idle damage-dense --loops 15 --compare target/before
```

Match GPU, driver, quality, Hz and instrumentation. Freeze the build throughout each run. Alternate order and keep missing or failed trials visible. Match the `test` interval after `warmup` to `interval.json` and `trace.csv`. `cpu_ns` covers all Axial threads. Compare CPU time per update as well when counts differ.

Measure energy separately with `--energy nvidia:0`. Meters may overlap, so avoid summing them. [Test API](testing.md) · [Submission and presentation](frames.md) · [Experiments](experiments.md)
