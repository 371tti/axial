"""Aggregate frame times within a monotonic measurement interval."""

import csv
import hashlib
import json


def stats(output):
    start, end = json.loads((output / "interval.json").read_text())
    with (output / "trace.csv").open() as f:
        rows = list(csv.DictReader(f))
    if not rows or rows[0]["event"] != "start" or rows[-1]["event"] != "end":
        raise ValueError("incomplete trace")
    frames = {}
    wakes = 0
    for row in rows:
        if start <= int(row["at_ns"]) < end:
            if row["event"] == "submit":
                frames[row["frame"]] = row
            elif row["event"] == "wake":
                wakes += 1
    gpu = {r["frame"]: r["gpu_ns"] for r in rows if r["event"] == "gpu"}
    views = {}
    for frame, row in frames.items():
        row["gpu_ns"] = gpu[frame]
        views.setdefault(row["viewport"], []).append(row)
    summary = {"elapsed_ns": end - start, "wakes": wakes, "views": {}}
    for view, samples in views.items():
        metrics = {"frames": len(samples)}
        for key in ("layout_ns", "list_ns", "record_ns", "gpu_ns", "redraw_pixels", "upload_bytes", "copy_bytes"):
            values = sorted(int(r[key]) for r in samples if r[key])
            if values:
                metrics[key + "_p95"] = values[(len(values) * 95 - 1) // 100]
        summary["views"][view] = metrics
    return summary


def conditions(case, output):
    with (output / "run.log").open(errors="replace") as log:
        device = next(line.strip() for line in log if line.startswith("Axial Vulkan:"))
    inputs = {file.name: hashlib.sha256(file.read_bytes()).hexdigest()
              for file in (case / "session.yaml", case / "config.yaml", case / "test.py")
              if file.exists()}
    return {"device": device, "inputs": inputs}


def compare(previous, current):
    if previous["conditions"] != current["conditions"]:
        raise ValueError("GPU, driver, session or benchmark changed")
    before, after = previous["metrics"], current["metrics"]
    delta = {"wakes": after["wakes"] - before["wakes"], "views": {}}
    for view in before["views"].keys() | after["views"].keys():
        old, new = before["views"].get(view, {}), after["views"].get(view, {})
        change = {"frames": new.get("frames", 0) - old.get("frames", 0)}
        for key in sorted((new.keys() & old.keys()) - {"frames"}):
            change[key] = new[key] - old[key]
        delta["views"][view] = change
    return delta
