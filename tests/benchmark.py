"""Aggregate frame times within a monotonic measurement interval."""

import csv
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path


def energy_result(joules, elapsed_ns):
    return {"elapsed_ns": elapsed_ns, "joules": joules, "mean_watts": joules * 1e9 / elapsed_ns}


def stats(output):
    interval = json.loads((output / "interval.json").read_text())
    start, end = interval["start_ns"], interval["end_ns"]
    with (output / "trace.csv").open() as f:
        rows = list(csv.DictReader(f))
    if not rows or rows[0]["event"] != "start" or rows[-1]["event"] != "end":
        raise ValueError("incomplete trace")
    # Attribute GPU work to its submission, even when it completes after end.
    gpu = {r["frame"]: r for r in rows if r["event"] == "gpu"}
    presented = {r["frame"]: r for r in rows if r["event"] == "flip"}
    frames = defaultdict(list)
    inspected = defaultdict(Counter)
    flips = Counter()
    wakes = shm_bytes = shm_commits = 0
    for row in rows:
        if None in row or None in row.values():
            raise ValueError("malformed trace row")
        if start <= int(row["at_ns"]) < end:
            if row["event"] == "submit":
                frame, submitted = row["frame"], int(row["at_ns"])
                row.setdefault("submit_ns", "")  # Earlier traces lack separate queue timings.
                row["gpu_ns"] = gpu[frame]["gpu_ns"]
                # Includes composition in the same submission as the capture.
                row["capture_gpu_ns"] = row["gpu_ns"] if int(row["copy_bytes"] or 0) else ""
                row["completion_ns"] = int(gpu[frame]["at_ns"]) - submitted
                row["presentation_ns"] = row["over_interval"] = ""
                if frame in presented:
                    flip = presented[frame]
                    row["presentation_ns"] = int(flip["at_ns"]) - submitted
                    row["over_interval"] = int(row["presentation_ns"] * int(flip["refresh_millihz"]) > 10**12)
                frames[row["viewport"]].append(row)
            elif row["event"] == "inspect":
                counters = inspected[row["viewport"]]
                for key in ("layout_ns", "list_ns"):
                    if row[key]:
                        counters["inspect_" + key + "_samples"] += 1
                        counters["inspect_" + key + "_total"] += int(row[key])
            elif row["event"] == "flip":
                flips[row["viewport"]] += 1
            elif row["event"] == "shm":
                shm_bytes += int(row["shm_bytes"])
                shm_commits += 1
            elif row["event"] == "wake":
                wakes += 1
    summary = {"elapsed_ns": end - start, "wakes": wakes, "shm_bytes": shm_bytes,
               "shm_commits": shm_commits, "views": {}}
    summary["cpu_ns"] = interval["cpu_ns"]
    summary["cpu_percent"] = 100 * interval["cpu_ns"] / (end - start)
    summary["energy"] = {}
    for source, reading in interval["energy"].items():
        a, b = reading["start"], reading["end"]
        if not a["at_ns"] <= start < end <= b["at_ns"]:
            raise ValueError(f"{source}: energy samples do not bracket the benchmark")
        joules = (b["uj"] - a["uj"]) / 1e6
        if joules <= 0:
            raise ValueError(f"{source}: energy counter stalled or reset, check source and interval")
        summary["energy"][source] = energy_result(joules, b["at_ns"] - a["at_ns"])
    for view in sorted(frames.keys() | flips.keys() | inspected.keys()):
        samples = frames[view]
        metrics = {"frames": len(samples), "flips": flips[view]}
        for key in ("layout_ns", "list_ns", "record_ns", "submit_ns", "gpu_ns", "capture_gpu_ns",
                    "completion_ns", "presentation_ns", "over_interval", "redraw_pixels", "scanout_copy_bytes",
                    "upload_bytes", "copy_bytes", "damage_rects", "redraw_rects", "draw_calls"):
            values = sorted(int(r[key]) for r in samples if r[key] != "")
            metrics[key + "_samples"] = len(values)
            if values:
                metrics[key + "_total"] = sum(values)
                metrics[key + "_p95"] = values[(len(values) * 95 - 1) // 100]
        for key in ("layout_ns", "list_ns"):
            for suffix in ("_samples", "_total"):
                name = "inspect_" + key + suffix
                metrics[name] = inspected[view][name]
        summary["views"][view] = metrics
    return summary


def conditions(case, output, loops):
    with (output / "run.log").open(errors="replace") as log:
        device = next(line.strip() for line in log if line.startswith("Axial Vulkan:"))
    files = [case / "session.yaml", case / "config.yaml", case / "test.py"]
    if case.name == "capture-rows":
        files.append(Path("crates/axial-rd-server/examples/capture_check.rs"))
    if case.name.startswith("damage-") or case.name == "capture-rows":
        files.extend([case.parent / "damage.py",
                      Path("crates/axial-wl/examples/wayland_check/damage.rs")])
    inputs = {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in files if f.exists()}
    models = {line.partition(":")[2].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
              if line.startswith("model name")}
    return {"device": device, "cpu": sorted(models), "inputs": inputs, "loops": loops}


COUNTERS = ("elapsed_ns", "cpu_ns", "wakes", "shm_bytes", "shm_commits")


def sum_intervals(report, names):
    """Sum measured intervals only. Different meters can cover overlapping hardware."""
    runs = [report[name]["metrics"] for name in names]
    meters = runs[0]["energy"].keys()
    if any(run["energy"].keys() != meters for run in runs):
        raise ValueError("energy meters changed between benchmarks")
    result = {key: sum(run[key] for run in runs) for key in COUNTERS}
    result["cpu_percent"] = 100 * result["cpu_ns"] / result["elapsed_ns"]
    result["energy"] = {}
    for name in meters:
        samples = [run["energy"][name] for run in runs]
        result["energy"][name] = energy_result(
            math.fsum(s["joules"] for s in samples), sum(s["elapsed_ns"] for s in samples)
        )
    return result


def totals(report, baseline=None):
    if not report or any(case["status"] != "PASS" for case in report.values()):
        return None
    names = list(report)
    result = {"cases": names, "metrics": sum_intervals(report, names)}
    if baseline is not None:
        result["delta"] = difference(sum_intervals(baseline, names), result["metrics"])
    return result


def difference(before, after):
    if before["energy"].keys() != after["energy"].keys():
        raise ValueError("energy meters changed")
    delta = {key: after[key] - before[key] for key in (*COUNTERS, "cpu_percent")}
    delta["energy"] = {
        name: {key: value - before["energy"][name][key] for key, value in values.items()}
        for name, values in after["energy"].items()
    }
    return delta


def compare(previous, current):
    if previous["conditions"] != current["conditions"]:
        raise ValueError("CPU, GPU, driver, session, benchmark or loop count changed")
    before, after = previous["metrics"], current["metrics"]
    delta = difference(before, after)
    delta["views"] = {}
    for view in before["views"].keys() | after["views"].keys():
        old, new = before["views"].get(view, {}), after["views"].get(view, {})
        change = {key: new.get(key, 0) - old.get(key, 0) for key in ("frames", "flips")}
        for key in sorted((new.keys() & old.keys()) - change.keys()):
            change[key] = new[key] - old[key]
        delta["views"][view] = change
    return delta


def display(result):
    if "metrics" in result:
        display_metrics(result["metrics"])
    if "delta" in result:
        display_metrics(result["delta"], delta=True)


def display_metrics(metrics, *, delta=False):
    """Keep elapsed time, energy, response and work in separate units."""
    prefix = "  Δ " if delta else "  "
    print(f"{prefix}Interval {metrics['elapsed_ns'] / 1e9:.3f} s, "
          f"{metrics['shm_bytes']:,} B SHM, {metrics['wakes']} dispatches")
    unit = "pp" if delta else "%"
    print(f"{prefix}Axial CPU {metrics['cpu_ns'] / 1e6:.3f} ms, {metrics['cpu_percent']:.2f} {unit}")
    for name, energy in metrics["energy"].items():
        print(f"{prefix}{name}  {energy['joules']:.3f} J, mean power {energy['mean_watts']:.3f} W")
    for view, data in metrics.get("views", {}).items():
        def p95(name):
            key = name + "_ns_p95"
            return f"{data[key] / 1000:.2f} µs" if key in data else "N/A"

        print(f"{prefix}View {view}  {data['frames']} submissions, {data['flips']} flips")
        print(f"{prefix}  Latency p95 from submit  GPU notification {p95('completion')}, "
              f"flip {p95('presentation')}")
        print(f"{prefix}  Processing p95  record {p95('record')}, GPU {p95('gpu')}")
        if "redraw_pixels_total" in data:
            print(f"{prefix}  Work  {data['redraw_pixels_total']:,} px, "
                  f"{data['draw_calls_total']:,} draws, {data['upload_bytes_total']:,} B uploaded")
        if data.get("scanout_copy_bytes_total"):
            print(f"{prefix}  Scanout  {data['scanout_copy_bytes_total']:,} B copied")
        if not delta and data.get("over_interval_samples"):
            print(f"{prefix}  Late flips (>1 interval)  {data['over_interval_total']}/{data['over_interval_samples']}")
        if data.get("copy_bytes_total"):
            print(f"{prefix}  Capture  {data['copy_bytes_total']:,} B copied, "
                  f"submission GPU p95 {p95('capture_gpu')}")
