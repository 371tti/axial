"""The benchmark must not conflate power, processing and presentation."""

import csv
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import benchmark
import rapl
from tools.measurement import interval, meter


class Benchmark(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name)
        self.window = {"start_ns": 100, "end_ns": 200, "cpu_ns": 125, "energy": {}}
        (self.out / "interval.json").write_text(json.dumps(self.window))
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

    def test_package_selection_and_rollover(self):
        for zone, name in [("intel-rapl:0", "package-0"), ("intel-rapl-mmio:0", "package-0"),
                           ("intel-rapl:0:0", "core"), ("intel-rapl:1", "package-1"),
                           ("intel-rapl:2", "psys")]:
            path = self.out / zone
            path.mkdir()
            (path / "name").write_text(name)
            (path / "energy_uj").write_text("9000000")
            (path / "max_energy_range_uj").write_text("10000000")
        zones = rapl.packages(self.out)
        self.assertEqual(zones, {"package-0": self.out / "intel-rapl:0",
                                 "package-1": self.out / "intel-rapl:1"})
        with patch.object(rapl, "packages", return_value=zones), rapl.open_packages(False) as meters:
            with interval(os.getpid(), [], meters) as window:
                (zones["package-0"] / "energy_uj").write_text("500000")
                (zones["package-1"] / "energy_uj").write_text("9500000")
        (self.out / "interval.json").write_text(json.dumps(window))
        values = benchmark.stats(self.out)["energy"]
        self.assertEqual([v["joules"] for v in values.values()], [1.5, 0.5])
        trace = next(iter(window["energy"].values()))
        self.assertNotIn("fd", trace)
        trace["end"]["uj"] = 8_000_000
        (self.out / "interval.json").write_text(json.dumps(window))
        with self.assertRaisesRegex(ValueError, "reset"):
            benchmark.stats(self.out)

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
