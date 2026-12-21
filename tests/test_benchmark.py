"""The benchmark must not conflate power, processing and presentation."""

import csv
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import benchmark
from tools.energy import meter


class Benchmark(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name)
        (self.out / "interval.json").write_text("[100, 200]")
        with (self.out / "trace.csv").open("w") as f:
            fields = ("event at_ns viewport frame gpu_ns shm_bytes layout_ns list_ns record_ns "
                      "redraw_pixels upload_bytes copy_bytes damage_rects redraw_rects draw_calls")
            writer = csv.DictWriter(f, fields.split())
            writer.writeheader()
            for event, at, view, frame, gpu in [
                ("start", 0, "", "", ""), ("submit", 90, 0, 1, ""), ("gpu", 110, "", 1, 5),
                ("submit", 120, 0, 2, ""), ("submit", 180, 1, 3, ""), ("gpu", 190, "", 2, 10),
                ("gpu", 210, "", 3, 0), ("flip", 240, 0, 2, ""), ("end", 250, "", "", ""),
            ]:
                writer.writerow(dict(event=event, at_ns=at, viewport=view, frame=frame, gpu_ns=gpu))

    def test_latency_follows_submissions(self):
        views = benchmark.stats(self.out)["views"]
        self.assertEqual(views["0"]["completion_ns_total"], 70)
        self.assertEqual(views["0"]["presentation_ns_p95"], 120)
        self.assertEqual(views["0"]["flips"], 0)
        self.assertEqual(views["1"]["gpu_ns_p95"], 0)
        self.assertEqual(views["1"]["completion_ns_p95"], 30)
        self.assertNotIn("presentation_ns_p95", views["1"])

    def test_discharge_and_counter_interval(self):
        path = self.out / "energy_now"
        status = self.out / "status"
        status.write_text("Discharging")
        with meter(str(path)) as (_, read):
            path.write_text("11000")
            a = read()
            path.write_text("10000")
            b = read()
            status.write_text("Charging")
            with self.assertRaises(ValueError):
                read()
        trace = {"start": {"at_ns": 0, "uj": a}, "end": {"at_ns": 2_000_000_000, "uj": b}}
        (self.out / "energy.json").write_text(json.dumps(trace))
        energy = benchmark.stats(self.out)["energy"]
        self.assertEqual(energy["joules"], 3.6)
        self.assertEqual(energy["mean_watts"], 1.8)
        trace["end"]["uj"] = a
        (self.out / "energy.json").write_text(json.dumps(trace))
        with self.assertRaises(ValueError):
            benchmark.stats(self.out)
