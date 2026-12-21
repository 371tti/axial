"""One completed capture per two-row update, including the first after idle."""

from damage import batch, start
import os
from select import select
from subprocess import PIPE


def capture(axial):
    batch(axial.client, 1)
    return int(axial.frames.readline())


def warmup(axial):
    start(axial, [[16, y, 1248, 20] for y in (48, 648)])
    client = axial.launch(axial.bin_dir / "examples/capture_check",
                          os.environ["AXIAL_TEST_CAPTURE"], stdout=PIPE)
    axial.frames = client.stdout
    assert axial.frames.readline(), "capture client exited before first frame"
    for _ in range(5):
        capture(axial)
    assert not select([axial.frames], [], [], 0.12)[0], "capture continued while idle"


def test(axial):
    encode_ns = sum(capture(axial) for _ in range(60))
    print(f"capture frames=60 encode_ns={encode_ns}", flush=True)
