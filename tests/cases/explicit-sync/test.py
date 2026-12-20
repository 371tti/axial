from subprocess import PIPE
from unittest import SkipTest


def test(axial):
    for mode in ("sync", "disconnect"):
        exercise(axial, mode)


def exercise(axial, mode):
    seats = [axial.seat(name) for name in ("seat0", "observer")]
    client = axial.launch(axial.bin_dir / "examples/wayland_check", mode,
                          stdin=PIPE, stdout=PIPE, text=True)

    def check(step, bgra):
        actual = client.stdout.readline().strip()
        if actual == "unsupported":
            raise SkipTest("No linux-drm-syncobj-v1 on selected GPU")
        assert actual == step, (step, actual)
        for seat in seats:
            def matches():
                frame = seat.capture()
                offset = (64 * frame.width + 64) * 4
                return frame.pixels[offset:offset + 4] == bgra
            axial.wait_until(matches)
        print("next", file=client.stdin, flush=True)

    red = bytes((0, 0, 255, 255))
    green = bytes((0, 255, 0, 255))
    check("waiting", red)
    check("ready", green)
    check("waiting", green)
    check("ready", green)
    assert client.stdout.readline().strip() == "destroyed"
    axial.wait_until(lambda: not seats[1].windows()["windows"])
    for seat in seats:
        seat.capture()
    print("next", file=client.stdin, flush=True)
    assert client.wait(timeout=5) == 0
