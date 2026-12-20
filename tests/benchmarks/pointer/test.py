import time


def move(axial, frames):
    seat = axial.seat("seat0")
    start = time.monotonic()
    for i in range(frames):
        seat.command(f"move {i * 7 % 1280} {i * 3 % 720}")
        time.sleep(max(0, start + (i + 1) / 60 - time.monotonic()))


def warmup(axial):
    move(axial, 60)


def test(axial):
    move(axial, 180)
