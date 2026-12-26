"""Launch and restore use the same grid, even after moving the camera."""
import sys
from pathlib import Path
from unittest import SkipTest


def test(axial):
    try:
        import gi
        gi.require_version("Gtk", "4.0")
    except (ImportError, ValueError) as error:
        raise SkipTest(str(error)) from error

    seat = axial.seat("alice")
    seat.info()  # Wait until the event loop is processing requests before reloading.
    # Limit this client to one set of wire devices regardless of GTK version.
    replacement = axial.config.with_suffix(".new")
    replacement.write_text(axial.config.read_text() + f"single_seat_apps: [{sys.executable!r}]\n")
    replacement.replace(axial.config)
    axial.wait_until(lambda: "Applied: single_seat_apps" in axial.log.read_text())
    axial.launch(sys.executable, Path(__file__).parent.parent / "mcp-gtk" / "widgets.py")

    def windows():
        return {w["id"]: w for w in seat.windows()["windows"]}

    axial.wait_until(lambda: len(windows()) == 2)
    shown = windows()
    first, last = sorted(shown, key=lambda i: shown[i]["rect"][0][0])
    left = [[0, 0], [640, 720]]
    right = [[640, 0], [640, 720]]
    assert [windows()[i]["rect"] for i in (first, last)] == [left, right], seat.windows()
    seat.wmc(f"minimize #{first}")
    seat.wmc(f"minimize #{last}")
    seat.command("view -1280 720")
    left[0] = [-1280, 720]
    right[0] = [-640, 720]

    def restore():
        for key in ["125 down", "15 down", "15 up", "125 up"]:
            seat.command("key " + key)
        assert seat.info().origin == (-1280, 720)

    restore()
    assert windows()[first]["minimized"]
    assert windows()[last]["rect"] == left
    restore()
    assert windows()[first]["rect"] == right
    assert not any(w["minimized"] for w in windows().values())
    seat.wmc(f"minimize #{last}")
    seat.command("view 0 0")
    plan = seat.wmc(f"restore #{last}")
    assert plan["tiles"][0]["rect"] == windows()[last]["rect"] == [[0, 0], [640, 720]]

    # A failed handoff must not resize the hidden window on a different Seat.
    seat.wmc(f"minimize #{first}")
    bob = axial.seat("bob")
    bob.wmc(f"move #{last}")
    bob.command("key 42 down")
    before = windows()
    try:
        seat.wmc(f"fullscreen #{first}")
    except RuntimeError as error:
        assert "input is busy" in str(error), error
    else:
        raise AssertionError("fullscreen succeeded during another Seat's key press")
    assert windows() == before and bob.info().focus == last
    bob.command("key 42 up")
    seat.wmc(f"fullscreen #{first}")
    assert seat.info().focus == first and windows()[first]["rect"][1] == [1280, 720]
