"""Run a single trusted test script inside a disposable Axial session."""

from contextlib import ExitStack
import json
import os
from pathlib import Path
import runpy
import shutil
import signal
import socket
import subprocess
import sys
import time
import traceback
from unittest import SkipTest
from typing import NamedTuple

from axial_socket import Frame, exchange
import energy


class Info(NamedTuple):
    size: tuple
    pointer: tuple
    origin: tuple
    zoom: float
    focus: int


class Seat:
    def __init__(self, sock, stream):
        self.sock, self.stream = sock, stream

    def command(self, line):
        reply = exchange(self.sock, self.stream, line)
        if isinstance(reply, Frame):
            return reply
        if reply == "OK" or reply.startswith("OK "):
            return reply[3:]
        raise RuntimeError(f"{line!r}: {reply}")

    def info(self):
        w, h, x, y, left, bottom, zoom, focus = self.command("info").split()
        return Info((int(w), int(h)), (float(x), float(y)),
                    (int(left), int(bottom)), float(zoom), int(focus))

    def windows(self):
        return json.loads(self.command("windows"))

    def viewports(self):
        return json.loads(self.command("viewports"))

    def wmc(self, command):
        return json.loads(self.command(f"wmc {command}"))

    def capture(self):
        return self.command("capture")


class Session:
    def __init__(self, process, resources, runtime):
        self.process = process
        self.bin_dir = Path(process.args[0]).parent
        self.resources = resources
        self.runtime = runtime
        self.config = runtime / "config.yaml"
        self.seats = {}

    def wait_until(self, predicate, timeout=5):
        deadline = time.monotonic() + timeout
        while self.process.poll() is None:
            result = predicate()
            if result:
                return result
            if time.monotonic() >= deadline:
                raise TimeoutError(f"condition not met within {timeout}s")
            time.sleep(0.01)
        raise RuntimeError(f"Axial exited unexpectedly ({self.process.returncode})")

    def seat(self, name):
        if name not in self.seats:
            sock = self.resources.enter_context(socket.socket(socket.AF_UNIX))
            path = self.runtime / f"axial-{name}.sock"

            def connect():
                try:
                    sock.connect(str(path))
                    return True
                except (FileNotFoundError, ConnectionRefusedError):
                    return False

            self.wait_until(connect, timeout=10)
            stream = self.resources.enter_context(sock.makefile("rb"))
            self.seats[name] = Seat(sock, stream)
        return self.seats[name]

    def launch(self, *args, **kwargs):
        client = subprocess.Popen(args, **kwargs)
        self.resources.callback(client.wait, timeout=2)
        self.resources.callback(client.terminate)
        return client


def run(binary, case, output, spec, bench):
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    config = runtime / "config.yaml"
    if (case / "config.yaml").exists():
        shutil.copyfile(case / "config.yaml", config)
    else:
        config.write_text("ime: inherit\n")

    cmd = [binary, "--headless", spec["headless"], "--config", config]
    for key in ("hz", "headless-gpu"):
        if key in spec:
            cmd.extend([f"--{key}", str(spec[key])])
    for seat in spec.get("seats", []):
        cmd.extend(["--agent", seat])
    if bench:
        cmd.extend(["--stats-csv", output / "trace.csv"])

    process = subprocess.Popen(cmd)
    try:
        with ExitStack() as resources:
            axial = Session(process, resources, runtime)
            axial.log = output / "run.log"
            # A session with capture disabled may have no control sockets.
            os.environ["WAYLAND_DISPLAY"] = axial.wait_until(
                lambda: next((p.name for p in runtime.glob("wayland-*") if p.is_socket()), None),
                timeout=10,
            )
            sys.path[:0] = [str(case.resolve()), str(case.resolve().parent)]
            script = runpy.run_path(str(case / "test.py"))
            if spec.get("energy") is not None:
                source, read = resources.enter_context(energy.meter(spec["energy"]))
            if bench and "warmup" in script:
                script["warmup"](axial)
            if spec.get("energy") is not None:
                before = energy.sample(read)
            start = time.monotonic_ns()
            for _ in range(spec.get("loops", 1)):
                if script["test"](axial) is not None:
                    raise TypeError("test(axial) must use assertions and return None")
            end = time.monotonic_ns()
            if spec.get("energy") is not None:
                samples = {"source": source, "start": before, "end": energy.sample(read)}
                (output / "energy.json").write_text(json.dumps(samples))
            if process.poll() is not None:
                raise RuntimeError(f"Axial exited during test ({process.returncode})")
    finally:
        process.terminate()
        status = process.wait(timeout=5)
    if status:
        raise RuntimeError(f"Axial exited with {status}")
    if bench:
        (output / "interval.json").write_text(json.dumps([start, end]))


def stop(signum, frame):
    raise TimeoutError("test runner requested shutdown")


if __name__ == "__main__":
    binary, case, output, spec, kind = sys.argv[1:]
    signal.signal(signal.SIGTERM, stop)
    try:
        run(binary, Path(case), Path(output), json.loads(spec), kind == "bench")
    except SkipTest as error:
        print(error)
        sys.exit(77)
    except Exception as error:
        traceback.print_exc()
        if isinstance(error, (TimeoutError, subprocess.TimeoutExpired)):
            sys.exit(124)
        sys.exit(1 if isinstance(error, AssertionError) else 2)
