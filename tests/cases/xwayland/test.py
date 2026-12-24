"""Two overlapping X windows occupy distinct places in the World."""

import os
from pathlib import Path
import re
import shutil
import signal
import sys
from unittest import SkipTest


def test(axial):
    if not shutil.which("Xwayland"):
        raise SkipTest("requires Xwayland")
    try:
        import gi
        gi.require_version("Gtk", "3.0")
    except (ImportError, ValueError) as error:
        raise SkipTest(str(error)) from error

    alice, bob = axial.seat("alice"), axial.seat("bob")
    display = axial.wait_until(lambda: re.search(r"Axial X11 display (:\d+)", axial.log.read_text()))[1]
    client = Path(__file__).with_name("client.py")

    def windows():
        return {w["title"]: w for w in alice.windows()["windows"]}

    for name, backend, x in [("left", "x11", 0), ("right", "x11", 1280), ("native", "wayland", 2560)]:
        axial.launch(sys.executable, client, name, env=dict(os.environ, DISPLAY=display, GDK_BACKEND=backend))
        window = axial.wait_until(lambda: windows().get(name))
        alice.wmc(f"place #{window['id']} {x} 0")

    def click_and_type(seat, name, code, expected):
        window = windows()[name]
        seat.command(f"view {window['rect'][0][0]} 0")
        seat.command("move 142 250")
        for command in ("button 272", f"key {code}"):
            seat.command(f"{command} down")
            seat.command(f"{command} up")
        log = axial.runtime / name
        axial.wait_until(lambda: expected in log.read_text().splitlines())
        assert log.read_text().splitlines() == ["click 142 250", expected], {
            n: (axial.runtime / n).read_text() for n in windows()
        }

    click_and_type(alice, "left", 30, "a")

    # Check the geometry received by the X client as well as the WM's target.
    for code, width in [(33, 1280), (19, 640)]:
        alice.command(f"key {code} down")
        alice.command(f"key {code} up")
        axial.wait_until(lambda: (axial.runtime / "left.size").read_text() == f"{width}x720")
        assert windows()["left"]["rect"][1] == [width, 720]

    click_and_type(bob, "right", 48, "b")

    # Only terminate the server that belongs to this disposable session.
    pid = axial.process.pid
    children = Path(f"/proc/{pid}/task/{pid}/children").read_text().split()
    servers = [int(child) for child in children
               if Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")[:2]
               == [b"Xwayland", display.encode()]]
    assert len(servers) == 1, servers
    os.kill(servers[0], signal.SIGKILL)
    axial.wait_until(lambda: set(windows()) == {"native"})
    click_and_type(alice, "native", 46, "c")
