"""Aggregate frame times within a monotonic measurement interval."""

import csv
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path


def stats(output):
    start, end = json.loads((output / "interval.json").read_text())
    with (output / "trace.csv").open() as f:
        rows = list(csv.DictReader(f))
    if not rows or rows[0]["event"] != "start" or rows[-1]["event"] != "end":
        raise ValueError("incomplete trace")
    # Attribute GPU work to its submission, even when it completes after end.
    gpu = {r["frame"]: r for r in rows if r["event"] == "gpu"}
    presented = {r["frame"]: int(r["at_ns"]) for r in rows if r["event"] == "flip"}
    frames = defaultdict(list)
    inspected = defaultdict(Counter)
    flips = Counter()
    wakes = shm_bytes = shm_commits = 0
    for row in rows:
        if None in row or row["shm_bytes"] is None:
            raise ValueError("malformed trace row")
        if start <= int(row["at_ns"]) < end:
            if row["event"] == "submit":
                frame, submitted = row["frame"], int(row["at_ns"])
                row["gpu_ns"] = gpu[frame]["gpu_ns"]
                row["completion_ns"] = int(gpu[frame]["at_ns"]) - submitted
                row["presentation_ns"] = presented[frame] - submitted if frame in presented else ""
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
    meter = output / "energy.json"
    if meter.exists():
        reading = json.loads(meter.read_text())
        a, b = reading["start"], reading["end"]
        if not a["at_ns"] <= start < end <= b["at_ns"]:
            raise ValueError("energy samples do not bracket the benchmark")
        joules = (b["uj"] - a["uj"]) / 1e6
        if joules <= 0:
            raise ValueError("energy counter stalled or reset, check source and interval")
        elapsed = b["at_ns"] - a["at_ns"]
        summary["energy"] = {"elapsed_ns": elapsed, "joules": joules,
                             "mean_watts": joules * 1e9 / elapsed}
    for view in sorted(frames.keys() | flips.keys() | inspected.keys()):
        samples = frames[view]
        metrics = {"frames": len(samples), "flips": flips[view]}
        for key in ("layout_ns", "list_ns", "record_ns", "gpu_ns", "completion_ns",
                    "presentation_ns", "redraw_pixels",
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


def conditions(case, output, loops=1):
    with (output / "run.log").open(errors="replace") as log:
        device = next(line.strip() for line in log if line.startswith("Axial Vulkan:"))
    files = [case / "session.yaml", case / "config.yaml", case / "test.py"]
    if case.name.startswith("damage-"):
        files.extend([case.parent / "damage.py",
                      Path("crates/axial-wl/examples/wayland_check/damage.rs")])
    inputs = {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in files if f.exists()}
    meter = output / "energy.json"
    return {"device": device, "inputs": inputs, "loops": loops,
            "meter": json.loads(meter.read_text())["source"] if meter.exists() else None}


def compare(previous, current):
    if previous["conditions"] != current["conditions"]:
        raise ValueError("GPU, driver, session, benchmark, loop count or energy meter changed")
    before, after = previous["metrics"], current["metrics"]
    delta = {key: after[key] - before[key]
             for key in ("elapsed_ns", "wakes", "shm_bytes", "shm_commits")}
    if current["conditions"]["meter"] is not None:
        delta["energy"] = {key: value - before["energy"][key]
                           for key, value in after["energy"].items()}
    delta["views"] = {}
    for view in before["views"].keys() | after["views"].keys():
        old, new = before["views"].get(view, {}), after["views"].get(view, {})
        change = {key: new.get(key, 0) - old.get(key, 0) for key in ("frames", "flips")}
        for key in sorted((new.keys() & old.keys()) - change.keys()):
            change[key] = new[key] - old[key]
        delta["views"][view] = change
    return delta


def display(metrics, prefix="  "):
    """Keep elapsed time, energy, response and work in separate units."""
    print(f"{prefix}Interval {metrics['elapsed_ns'] / 1e9:.3f} s, "
          f"{metrics['shm_bytes']:,} B SHM, {metrics['wakes']} dispatches")
    if "energy" in metrics:
        energy = metrics["energy"]
        print(f"{prefix}Energy {energy['joules']:.3f} J, mean power {energy['mean_watts']:.3f} W")
    for view, data in metrics["views"].items():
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
