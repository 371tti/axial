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
    gpu = {r["frame"]: r["gpu_ns"] for r in rows if r["event"] == "gpu"}
    frames = defaultdict(list)
    inspected = defaultdict(Counter)
    flips = Counter()
    wakes = shm_bytes = shm_commits = 0
    for row in rows:
        if None in row or row["shm_bytes"] is None:
            raise ValueError("malformed trace row")
        if start <= int(row["at_ns"]) < end:
            if row["event"] == "submit":
                row["gpu_ns"] = gpu[row["frame"]]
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
    for view in sorted(frames.keys() | flips.keys() | inspected.keys()):
        samples = frames[view]
        metrics = {"frames": len(samples), "flips": flips[view]}
        for key in ("layout_ns", "list_ns", "record_ns", "gpu_ns", "redraw_pixels",
                    "upload_bytes", "copy_bytes", "damage_rects", "redraw_rects", "draw_calls"):
            values = sorted(int(r[key]) for r in samples if r[key])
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


def conditions(case, output):
    with (output / "run.log").open(errors="replace") as log:
        device = next(line.strip() for line in log if line.startswith("Axial Vulkan:"))
    files = [case / "session.yaml", case / "config.yaml", case / "test.py"]
    if case.name.startswith("damage-"):
        files.extend([case.parent / "damage.py",
                      Path("crates/axial-wl/examples/wayland_check/damage.rs")])
    inputs = {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in files if f.exists()}
    return {"device": device, "inputs": inputs}


def compare(previous, current):
    if previous["conditions"] != current["conditions"]:
        raise ValueError("GPU, driver, session or benchmark changed")
    before, after = previous["metrics"], current["metrics"]
    delta = {key: after[key] - before[key]
             for key in ("elapsed_ns", "wakes", "shm_bytes", "shm_commits")}
    delta["views"] = {}
    for view in before["views"].keys() | after["views"].keys():
        old, new = before["views"].get(view, {}), after["views"].get(view, {})
        change = {key: new.get(key, 0) - old.get(key, 0) for key in ("frames", "flips")}
        for key in sorted((new.keys() & old.keys()) - change.keys()):
            change[key] = new[key] - old[key]
        delta["views"][view] = change
    return delta
