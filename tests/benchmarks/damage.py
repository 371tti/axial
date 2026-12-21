"""A batch ends when the compositor sends the last frame callback."""

import json
from subprocess import PIPE


def batch(client, count):
    print(count, file=client.stdin, flush=True)
    if client.stdout.readline().strip() != "done":
        raise RuntimeError("damage client exited before its last frame")


def start(axial, rectangles):
    axial.client = axial.launch(
        axial.bin_dir / "examples/wayland_check", "bench", json.dumps(rectangles),
        stdin=PIPE, stdout=PIPE, text=True,
    )
    batch(axial.client, 12)


def test(axial):
    batch(axial.client, 120)
