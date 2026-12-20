import shutil
from unittest import SkipTest


def test(axial):
    if not shutil.which("zenity"):
        raise SkipTest("requires zenity")
    seat = axial.seat("alice")
    axial.launch("zenity", "--text-info", "--title=Axial resize test", "--width=360", "--height=240")
    window = axial.wait_until(lambda: seat.windows()["windows"])[0]
    target = f"#{window['id']}"
    seat.wmc(f"resize {target} full")
    state = seat.windows()
    assert state["windows"][0]["rect"] == state["view"], state
    seat.wmc(f"resize {target} 50vw 100vh")
    rect = seat.windows()["windows"][0]["rect"]
    assert rect[1] == [640, 720], rect
