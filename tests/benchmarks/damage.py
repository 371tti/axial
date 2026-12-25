"""A batch ends when the compositor sends the last frame callback."""

import json
from subprocess import PIPE


def batch(client, count):
    print(count, file=client.stdin, flush=True)
    if client.stdout.readline().strip() != "done":
        raise RuntimeError("damage client exited before its last frame")


def launch(axial, rectangles, cycle=False):
    client = axial.launch(
        axial.bin_dir / "examples/wayland_check", "bench", json.dumps(rectangles),
        *(["cycle"] if cycle else []),
        stdin=PIPE, stdout=PIPE, text=True,
    )
    batch(client, 12)
    return client


def start(axial, rectangles, *, cover_x=None, cycle=False):
    axial.client = launch(axial, rectangles, cycle)
    if cover_x is not None:
        seat = axial.seat("mover")
        seat.command("attach Axial-1")
        launch(axial, [])
        back, front = sorted(w["id"] for w in seat.windows()["windows"])
        seat.wmc(f"place #{back} 0 0")
        seat.wmc(f"place #{front} {cover_x} 0")
        seat.command("view 0 0")
        batch(axial.client, 12)


def test(axial):
    batch(axial.client, 120)
