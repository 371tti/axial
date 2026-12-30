"""Two independent MCP clients. In live mode each operator starts their own process."""

from pathlib import Path
import json
import subprocess
import sys
from time import monotonic, sleep

import atlas
import iris

PARTS = {"Iris": iris, "Atlas": atlas}


class Actor:
    def __init__(self, mcp):
        self.mcp = mcp
        self.start = None
        self.moves = []

    def wait(self, seconds):
        sleep(max(0, self.start + seconds - monotonic()))

    def act(self, **action):
        observation = self.mcp.call("observe", region=[0, 0, 1, 1])
        before = monotonic()
        self.mcp.call("act", observation_id=observation["observation_id"], actions=[action])
        if self.start:
            begin, end = before - self.start, monotonic() - self.start
            if action["op"] == "move":
                self.moves.append((begin, end))
            print(f"{begin:.3f} {end:.3f}", action, flush=True)

    def move(self, x, y, ms):
        self.act(op="move", x=x, y=y, duration_ms=ms)

    def key(self, *keys):
        self.act(op="key", keys=keys)

    def type(self, text, interval):
        start = monotonic()
        for i, char in enumerate(text):
            sleep(max(0, start + i * interval - monotonic()))
            self.key({" ": "Space", ".": "Dot", "-": "Minus"}.get(char, char.upper()))


def participate(runtime, name):
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tests/cases"))
    from mcp_client import Mcp

    class Connection:
        bin_dir = Path((runtime / "bin").read_text())

        @staticmethod
        def wait_until(predicate):
            assert predicate(), "No recording session"

        @staticmethod
        def launch(*args, **kwargs):
            return subprocess.Popen(args, env={"XDG_RUNTIME_DIR": runtime, "HOME": runtime / "home"},
                                    **kwargs)

    connection = Connection()
    connection.runtime = runtime
    mcp = Mcp(connection, "--create", "1920x1080", "--input")
    try:
        mcp.call("start", viewport=name + "View", seat=name)
        actor = Actor(mcp)
        left = 0 if name == "Iris" else 960
        actor.act(op="click", x=left + 256, y=360)
        actor.move(left + 735, 305, 0)
        (runtime / name).touch()
        while not (runtime / "start").exists():
            if not (runtime / "bin").exists():
                raise RuntimeError("Recording stopped")
            sleep(.025)
        actor.start = float((runtime / "start").read_text())
        PARTS[name].play(actor)
        actor.wait(12.3)
        (runtime / (name + ".done")).write_text(json.dumps(actor.moves))
    finally:
        mcp.close()


def film(a, seat, live):
    from video import record

    (a.runtime / "bin").write_text(str(a.bin_dir))
    for name in PARTS:
        if live:
            print("python3 -B tools/record/actors.py", a.runtime, name)
        else:
            a.launch(sys.executable, "-B", __file__, a.runtime, name)
    a.wait_until(lambda: all((a.runtime / name).exists() for name in PARTS), timeout=240 if live else 8)
    start = monotonic() + 1
    marker = a.runtime / "clock"
    marker.write_text(str(start))
    marker.rename(a.runtime / "start")
    record(seat, "axial-mcp", 12, [
        (.1, 3.1, 914, "Iris", "Edit radius", "#b8eba8"),
        (3.15, 6.75, 914, "Iris", "Edit duration", "#b8eba8"),
        (6.8, 8.9, 914, "Iris", "Save   :w", "#b8eba8"),
        (.1, 2.5, 1876, "Atlas", "Read config.yaml", "#bacaff"),
        (2.55, 11.8, 1876, "Atlas", "Check both values", "#bacaff"),
    ], start=start, bottom=148)
    logs = [a.runtime / (name + ".done") for name in PARTS]
    a.wait_until(lambda: all(path.exists() for path in logs))
    left, right = [json.loads(path.read_text()) for path in logs]
    assert any(max(x, u) < min(y, v) for x, y in left for u, v in right), "No simultaneous motion"
    for path in (a.config, a.runtime / "terminal.log"):
        output = path.read_text().splitlines()
        assert "window_corner_radius: 24" in output and "  duration_ms: 380" in output, path


if __name__ == "__main__":
    participate(Path(sys.argv[1]), sys.argv[2])
