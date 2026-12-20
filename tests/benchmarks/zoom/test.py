import shutil
import time
from pathlib import Path
from unittest import SkipTest


def zoom(axial, frames):
    seat = axial.seat("driver")
    start = time.monotonic()
    for i in range(frames):
        seat.command(f"zoom {0.5 + abs(i % 60 - 30) / 60}")
        time.sleep(max(0, start + (i + 1) / 60 - time.monotonic()))


def warmup(axial):
    if not shutil.which("zenity"):
        raise SkipTest("requires zenity")
    seat = axial.seat("driver")
    seat.command("attach Axial-1")
    axial.launch("zenity", "--text-info", "--filename", Path(__file__).resolve())
    axial.wait_until(lambda: seat.windows()["windows"])
    zoom(axial, 60)


def test(axial):
    zoom(axial, 180)
