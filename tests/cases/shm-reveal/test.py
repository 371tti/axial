from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "benchmarks"))
from damage import batch, start


def test(axial):
    # One overlapping pair forces a repack, the other bands allow packed writes.
    bands = [[16, 8 + 44 * i, 1248, 20] for i in range(16)]
    bands[1][1] = 18
    start(axial, bands, cover_x=0, cycle=True)
    seat = axial.seat("mover")
    front = max(w["id"] for w in seat.windows()["windows"])
    for count in (120, 7, 2):
        covered = seat.capture().pixels
        batch(axial.client, count)
        seat.wmc(f"place #{front} 1600 0")
        exposed = seat.capture().pixels
        # Replaying one cycle in full view must yield the same image.
        batch(axial.client, 2 * len(bands))
        assert covered != exposed == seat.capture().pixels
        seat.wmc(f"place #{front} 0 0")
