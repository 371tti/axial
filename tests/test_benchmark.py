"""The benchmark must not conflate power, processing and presentation."""

import csv
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import benchmark
from tools.measurement import interval, meter


class Benchmark(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name)
        self.window = {"start_ns": 100, "end_ns": 200, "cpu_ns": 125, "energy": {}}
        (self.out / "interval.json").write_text(json.dumps(self.window))
        with (self.out / "trace.csv").open("w") as f:
            fields = ("event at_ns viewport frame gpu_ns shm_bytes layout_ns list_ns record_ns submit_ns "
                      "redraw_pixels upload_bytes copy_bytes damage_rects redraw_rects draw_calls "
                      "scanout_copy_bytes refresh_millihz")
            writer = csv.DictWriter(f, fields.split())
            writer.writeheader()
            for event, at, view, frame, gpu in [
                ("start", 0, "", "", ""), ("submit", 90, 0, 1, ""), ("gpu", 110, "", 1, 5),
                ("submit", 120, 0, 2, ""), ("submit", 180, 1, 3, ""), ("gpu", 190, "", 2, 10),
                ("submit", 195, 2, 4, ""), ("gpu", 210, "", 3, 0), ("gpu", 235, "", 4, 10),
                ("flip", 20_000_120, 0, 2, ""), ("flip", 20_000_195, 2, 4, ""),
                ("end", 20_000_250, "", "", ""),
            ]:
                writer.writerow(dict(event=event, at_ns=at, viewport=view, frame=frame, gpu_ns=gpu,
                                     submit_ns=8 if event == "submit" and frame == 2 else "",
                                     copy_bytes=64 if event == "submit" and frame == 2 else 0,
                                     scanout_copy_bytes=128 if event == "submit" and frame == 3 else 0,
                                     refresh_millihz={0: 60000, 2: 30000}[view] if event == "flip" else ""))

    def test_latency_follows_submissions(self):
        views = benchmark.stats(self.out)["views"]
        self.assertEqual(views["0"]["completion_ns_total"], 70)
        self.assertEqual(views["0"]["submit_ns_p95"], 8)
        self.assertEqual(views["0"]["presentation_ns_p95"], 20_000_000)
        self.assertEqual(views["0"]["flips"], 0)
        self.assertEqual(views["0"]["capture_gpu_ns_p95"], 10)
        self.assertEqual(views["1"]["gpu_ns_p95"], 0)
        self.assertEqual(views["1"]["completion_ns_p95"], 30)
        self.assertNotIn("presentation_ns_p95", views["1"])

    def test_scanout_is_accounted_per_output(self):
        views = benchmark.stats(self.out)["views"]
        # The same 20 ms exceeds one period at 60 Hz, but fits at 30 Hz.
        self.assertEqual(views["0"]["over_interval_total"], 1)
        self.assertEqual(views["2"]["over_interval_total"], 0)
        self.assertEqual(views["1"]["over_interval_samples"], 0)
        self.assertEqual(views["1"]["scanout_copy_bytes_total"], 128)
        self.assertNotIn("capture_gpu_ns_p95", views["1"])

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
        self.window["energy"]["battery"] = trace
        (self.out / "interval.json").write_text(json.dumps(self.window))
        energy = benchmark.stats(self.out)["energy"]["battery"]
        self.assertEqual(energy["joules"], 3.6)
        self.assertEqual(energy["mean_watts"], 1.8)
        trace["end"]["uj"] = a
        (self.out / "interval.json").write_text(json.dumps(self.window))
        with self.assertRaises(ValueError):
            benchmark.stats(self.out)

    def test_process_cpu_and_meters_are_independent(self):
        self.assertEqual(benchmark.stats(self.out)["cpu_percent"], 125)
        package, gpu = self.out / "energy_uj", self.out / "energy1_input"
        package.write_text("0")
        gpu.write_text("3000000")
        with interval(os.getpid(), [str(package), str(gpu)]) as window:
            package.write_text("1000000")
            gpu.write_text("5500000")
        (self.out / "interval.json").write_text(json.dumps(window))
        metrics = benchmark.stats(self.out)
        self.assertEqual(metrics["energy"][str(package)]["joules"], 1)
        self.assertEqual(metrics["energy"][str(gpu)]["joules"], 2.5)
        self.assertEqual(metrics["views"], {})
        with self.assertRaisesRegex(ValueError, "duplicate meter"):
            with interval(os.getpid(), [str(package), str(package)]):
                self.fail("duplicate counter accepted")

    def test_totals_use_selected_intervals_and_each_meters_elapsed_time(self):
        def case(seconds, cpu, joules):
            ns = seconds * 1_000_000_000
            return {"status": "PASS", "metrics": {
                "elapsed_ns": ns, "cpu_ns": cpu * 1_000_000_000, "wakes": 0,
                "shm_bytes": 0, "shm_commits": 0, "energy": {
                    "gpu": benchmark.energy_result(joules, ns),
                    "package": benchmark.energy_result(10, ns + 500_000_000),
                },
            }}

        runs = {"idle": case(1, 0, 2), "active": case(3, 2, 18)}
        baseline = {**runs, "active": case(3, 1, 12), "other": case(1, 1, 50)}
        totals = benchmark.totals(runs, baseline)
        metrics = totals["metrics"]
        self.assertEqual(metrics["cpu_percent"], 50)
        self.assertEqual(metrics["energy"]["gpu"]["joules"], 20)
        self.assertEqual(metrics["energy"]["gpu"]["mean_watts"], 5)
        self.assertEqual(metrics["energy"]["package"]["mean_watts"], 4)
        self.assertEqual(totals["delta"]["energy"]["gpu"]["joules"], 6)
        self.assertIsNone(benchmark.totals({**runs, "zoom": {"status": "SKIP"}}))
        del runs["idle"]["metrics"]["energy"]["gpu"]
        with self.assertRaisesRegex(ValueError, "meters changed"):
            benchmark.totals(runs)
