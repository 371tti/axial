"""Run the Axial verification suites from the repository root."""

import argparse
from contextlib import suppress
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

import benchmark

TARGET = Path(os.getenv("CARGO_TARGET_DIR", "target")).resolve()
RESULTS = TARGET / "verification"
SUITES = {"case": Path("tests/cases"), "bench": Path("tests/benchmarks")}


def basic(gpu):
    yield "benchmark", "python3 -EB -m unittest discover -s tests"
    yield "fmt", "cargo fmt --all -- --check"
    yield "clippy", "python3 packaging/cargo.py clippy --locked --workspace --all-targets -- -D warnings"
    yield "unit", "python3 packaging/cargo.py test --workspace --locked"
    if gpu:
        yield "offscreen", "cargo run --locked -p axial-renderer --example offscreen"
        yield "runtime", "python3 packaging/cargo.py test --locked -p axial --bin axial -- --ignored --nocapture"
        yield "replay", "python3 packaging/cargo.py test --locked -p axial-renderer --lib -- --ignored --nocapture"
        yield "control", "python3 packaging/cargo.py test --locked -p axial --test control -- --ignored --nocapture"


def environment(path, bench):
    import yaml

    spec = yaml.safe_load((path / "session.yaml").read_text())
    if not isinstance(spec, dict) or not isinstance(spec.get("headless"), str):
        raise ValueError("session.yaml requires headless: WIDTHxHEIGHT")
    unknown = spec.keys() - {"headless", "seats", "hz", "gpu", "env", "timeout"}
    if unknown:
        raise ValueError(f"unknown session options: {unknown}")
    seats = spec.get("seats", [])
    if not isinstance(seats, list) or not all(isinstance(s, str) for s in seats):
        raise ValueError("seats must be a list of names")
    timeout = spec.get("timeout", 30)
    if type(timeout) is not int or timeout <= 0:
        raise ValueError("timeout must be a positive number of seconds")
    extra = spec.pop("env", {})
    if not isinstance(extra, dict) or not all(
        isinstance(k, str) and isinstance(v, str) for k, v in extra.items()
    ):
        raise ValueError("env must map names to strings")
    if bench and {"VK_INSTANCE_LAYERS", "VK_LAYER_VALIDATE_SYNC"} & extra.keys():
        raise ValueError("benchmark sessions must not enable validation")
    return spec, extra, timeout


def run_process(cmd, log, timeout, env):
    # One process group per job, including any clients started by the script.
    with log.open("w") as stream:
        proc = subprocess.Popen(cmd, env=env, start_new_session=True,
                                stdout=stream, stderr=subprocess.STDOUT)
        try:
            code = proc.wait(timeout=timeout)
        except (subprocess.TimeoutExpired, KeyboardInterrupt):
            proc.terminate()
            with suppress(subprocess.TimeoutExpired):
                proc.wait(timeout=3)
            raise
        finally:
            with suppress(ProcessLookupError):
                os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()
    if code == 124:
        return "TIMEOUT"
    if code:
        return {77: "SKIP", 2: "ERROR"}.get(code, "FAIL")
    with log.open(errors="replace") as stream:
        if any("Validation Error:" in line or "VALIDATION-ERROR" in line for line in stream):
            return "FAIL"
    return "PASS"


def run_session(kind, path, output, energy=(), loops=1):
    bench = kind == "bench"
    spec, extra, timeout = environment(path, bench)
    spec.update(energy=energy, loops=loops)
    binary = TARGET / ("release" if bench else "debug") / "axial"
    cmd = [sys.executable, "-EBu", "tools/headless.py", binary, path, output,
           json.dumps(spec), kind]
    with tempfile.TemporaryDirectory(prefix="axial-", dir="/tmp") as tmp:
        env = {k: os.environ[k] for k in ("PATH", "LANG", "LC_ALL", "TZ") if k in os.environ}
        env.update(extra)
        env.update(HOME=tmp, XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=tmp + "/config",
                   XDG_STATE_HOME=tmp + "/state", XDG_CACHE_HOME=tmp + "/cache",
                   XDG_DATA_HOME=tmp + "/data", DBUS_SESSION_BUS_ADDRESS="unix:path=" + tmp + "/bus")
        if "AXIAL_PRIVATE_BUS" in extra:
            if not shutil.which("dbus-run-session") or not shutil.which("dbus-update-activation-environment"):
                (output / "run.log").write_text("D-Bus session tools required\n")
                return "SKIP"
            session = Path("session").resolve()
            env.update(XDG_CURRENT_DESKTOP="Axial", XDG_SESSION_TYPE="wayland",
                       XDG_CONFIG_DIRS=f"{session}:/etc/xdg", XDG_DATA_DIRS=f"{session}:/usr/share")
            cmd = ["dbus-run-session", "--", *cmd]
        return run_process(cmd, output / "run.log", timeout * loops, env)


def jobs(kind, args):
    if kind == "basic":
        return dict(basic(args.gpu or args.suite == "all"))
    found = {p.name: p for p in sorted(SUITES[kind].iterdir())
             if p.is_dir() and not p.name.startswith((".", "_"))}
    names = args.names
    if args.failed:
        report = RESULTS / kind / "report.json"
        if not report.exists():
            raise SystemExit(f"No previous {kind} report")
        names = [n for n, r in json.loads(report.read_text()).items()
                 if r["status"] not in ("PASS", "SKIP")]
        if not names:
            print(f"No failed {kind} jobs")
            return {}
    unknown = set(names) - found.keys()
    if unknown:
        raise SystemExit(f"Unknown {kind}: {', '.join(sorted(unknown))}")
    if not found:
        raise SystemExit(f"No {kind} jobs discovered")
    return {name: found[name] for name in names} if names else found


def suite(kind, args):
    selected = jobs(kind, args)
    if args.list:
        for name in selected:
            print(kind, name)
        return True
    if not selected:
        return True
    root = RESULTS / kind
    root.mkdir(parents=True, exist_ok=True)
    totals_path = root / "totals.json"
    baseline = None
    if args.compare:
        baseline = json.loads((args.compare / "report.json").read_text())
        missing = selected.keys() - baseline.keys()
        if missing:
            raise SystemExit(f"Missing from baseline: {', '.join(sorted(missing))}")
    if kind != "basic":
        cmd = [sys.executable, "packaging/cargo.py", "build", "--locked", "-p", "axial", "-p", "axial-ui", "-p", "axial-wl",
               "--bins", "--example", "wayland_check"]
        if kind == "bench":
            cmd.append("--release")
            if "capture-rows" in selected:
                cmd.extend(["-p", "axial-rd-server", "--example", "capture_check"])
        else:
            cmd.extend(["-p", "axial-mcp"])
        subprocess.run(cmd, check=True)

    report = {}
    if kind == "bench":
        totals_path.unlink(missing_ok=True)
    env = os.environ.copy()
    env.pop("AXIAL_PRIVATE_BUS", None)
    for name, job in selected.items():
        directory = root / name
        directory.mkdir(exist_ok=True)
        for file in ("trace.csv", "interval.json", "energy.json", "run.log"):
            (directory / file).unlink(missing_ok=True)
        print(f"{kind}/{name} ... ", end="", flush=True)
        start = time.monotonic()
        result = {}
        try:
            if kind == "basic":
                status = run_process(job.split(), directory / "run.log", 900, env)
            else:
                status = run_session(kind, job, directory, args.energy, args.loops)
            if kind == "bench" and status == "PASS":
                result["conditions"] = benchmark.conditions(job, directory, args.loops)
                result["metrics"] = benchmark.stats(directory)
                if baseline is not None:
                    result["delta"] = benchmark.compare(baseline[name], result)
        except subprocess.TimeoutExpired:
            status = "TIMEOUT"
        except Exception as error:
            status = "ERROR"
            result["error"] = str(error)
        result.update(status=status, seconds=round(time.monotonic() - start, 3))
        report[name] = result
        print(status, result.get("error", ""), flush=True)
        if kind == "bench":
            benchmark.display(result)
        if status != "PASS" and (directory / "run.log").exists():
            print(directory / "run.log")
    path = root / "report.json"
    path.write_text(json.dumps(report, indent=2) + "\n")
    print(path)
    if kind == "bench":
        try:
            totals = benchmark.totals(report, baseline)
        except ValueError as error:
            print(f"Cannot total benchmarks: {error}", file=sys.stderr)
            return False
        if totals is None:
            print("Incomplete benchmark selection, no total")
            if args.save:
                return False
        else:
            totals_path.write_text(json.dumps(totals, indent=2) + "\n")
            if len(report) > 1:
                print(f"Total over {len(report)} measurement intervals")
                benchmark.display(totals)
    if args.save:
        args.save.mkdir(parents=True)
        shutil.copyfile(path, args.save / "report.json")
        shutil.copyfile(totals_path, args.save / "totals.json")
        for name in report:
            shutil.copytree(root / name, args.save / name)
        print("Saved", args.save)
    return all(r["status"] in ("PASS", "SKIP") for r in report.values())


def main():
    parser = argparse.ArgumentParser(prog="./test.sh", description=__doc__,
        epilog="Physical display only: ./test.sh display [OUTPUT [HZ [SECONDS]]]")
    parser.add_argument("suite", choices=["basic", "case", "bench", "all"])
    parser.add_argument("names", nargs="*", help="case or benchmark directories (default: all)")
    parser.add_argument("--list", action="store_true", help="list jobs without building")
    parser.add_argument("--failed", action="store_true", help="repeat failed scripts")
    parser.add_argument("--gpu", action="store_true", help="include offscreen Vulkan in basic")
    parser.add_argument("--energy", action="append", default=[], metavar="METER",
                        help="repeat for each nvidia:INDEX or sysfs energy counter path")
    parser.add_argument("--loops", type=int, default=1,
                        help="benchmark iterations in one interval after warm-up")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--save", type=Path, metavar="DIR", help="save benchmark traces and results")
    group.add_argument("--compare", type=Path, metavar="DIR", help="compare to saved benchmarks")
    args = parser.parse_args()
    if (args.save or args.compare or args.energy or args.loops != 1) and args.suite != "bench":
        parser.error("--save, --compare, --energy and --loops are benchmark options")
    if args.loops < 1:
        parser.error("--loops must be positive")
    if args.save and (args.save.exists() or args.save.resolve().is_relative_to(RESULTS / "bench")):
        parser.error("choose a new directory outside the live benchmark results for --save")
    if args.compare and not (args.compare / "report.json").is_file():
        parser.error("--compare requires a saved benchmark directory")
    if (args.names or args.failed) and args.suite not in SUITES:
        parser.error("names and --failed are only valid for case or bench")
    if args.names and args.failed:
        parser.error("choose names or --failed")
    if args.gpu and args.suite != "basic":
        parser.error("--gpu is only valid for basic")
    kinds = ["basic", "case", "bench"] if args.suite == "all" else [args.suite]
    results = [suite(kind, args) for kind in kinds]
    return all(results)


if __name__ == "__main__":
    try:
        sys.exit(0 if main() else 1)
    except (KeyboardInterrupt, subprocess.CalledProcessError) as error:
        sys.exit(f"Interrupted: {error}")
