"""Exercise X11 geometry, input and clipboard with real GTK clients."""

import os
from pathlib import Path
import re
import shutil
import signal
from subprocess import PIPE
import sys
from unittest import SkipTest


def tap(seat, code):
    seat.command(f"key {code} down")
    seat.command(f"key {code} up")


def test(axial):
    if not shutil.which("Xwayland"):
        raise SkipTest("requires Xwayland")
    try:
        import gi
        gi.require_version("Gtk", "3.0")
        gi.require_version("GdkPixbuf", "2.0")
    except (ImportError, ValueError) as error:
        raise SkipTest(str(error)) from error

    local, bob = axial.seat("seat0"), axial.seat("bob")
    display = axial.wait_until(lambda: re.search(r"Axial X11 display (:\d+)", axial.log.read_text()))[1]
    client = Path(__file__).with_name("client.py")

    def windows():
        return {w["title"]: w for w in bob.windows()["windows"]}

    clients = {}
    for name, x in [("left", 0), ("right", 1280), ("native", 1920), ("reader", 640), ("video", 3840)]:
        env = dict(os.environ, DISPLAY=display, GDK_BACKEND="wayland" if name in ("native", "reader") else "x11")
        clients[name] = axial.launch(sys.executable, client, name, env=env, stdin=PIPE if name == "left" else None)
        window = axial.wait_until(lambda: windows().get(name))
        bob.wmc(f"place #{window['id']} {x} 0")

    def resume_owner():
        clients["left"].stdin.write(b".")
        clients["left"].stdin.flush()

    def click(seat, x, y):
        seat.command(f"move {x} {y}")
        seat.command("button 272 down")
        seat.command("button 272 up")

    def click_and_type(seat, name, code, expected):
        window = windows()[name]
        log = axial.runtime / name
        start = len(log.read_text().splitlines())
        click(seat, window["rect"][0][0] - seat.info().origin[0] + 142, 250)
        tap(seat, code)
        axial.wait_until(lambda: expected in log.read_text().splitlines()[start:])
        assert log.read_text().splitlines()[start] == "click 142 250"

    axial.wait_until(lambda: (axial.runtime / "right.size").read_text() == "631x720")
    axial.wait_until(lambda: (axial.runtime / "video.size").read_text() == "640x360")
    click_and_type(local, "left", 30, "a")

    # Check the geometry received by the X client as well as the WM's target.
    for code, width in [(33, 1280), (19, 640)]:
        tap(local, code)
        axial.wait_until(lambda: (axial.runtime / "left.size").read_text() == f"{width}x720")
        assert windows()["left"]["rect"][1] == [width, 720]

    left = windows()["left"]["id"]
    bob.wmc(f"minimize #{left}")
    axial.wait_until(lambda: windows()["left"]["minimized"])
    clients["left"].send_signal(signal.SIGUSR1)
    axial.wait_until(lambda: local.info().focus == left and not windows()["left"]["minimized"])

    # GTK 3 may set the selection on the first wl_data_device even for Bob's
    # key serial. Only Bob should see the image, including through Xwayland.
    bob.command("view 1280 0")
    click_and_type(bob, "native", 23, "i")
    bob.command("view 0 0")
    click_and_type(local, "left", 23, "no image")

    # GTK 3 owns one clipboard per display. Use another process for seat0.
    # Hold TARGETS until both paste and an unrelated key reach the reader.
    click_and_type(local, "left", 20, "t")
    click_and_type(local, "reader", 20, "日本語")
    click_and_type(local, "left", 32, "d")
    reader = axial.runtime / "reader"
    start = len(reader.read_text().splitlines())
    click_and_type(local, "reader", 20, "t")
    tap(local, 30)
    axial.wait_until(lambda: "a" in reader.read_text().splitlines()[start:])
    resume_owner()
    axial.wait_until(lambda: "日本語の続き" in reader.read_text().splitlines()[start:])

    # When the source offers only an image, publish the full offer on TARGETS.
    click_and_type(local, "left", 34, "g")
    click_and_type(local, "reader", 30, "a")
    resume_owner()
    axial.wait_until(lambda: "image ready" in reader.read_text().splitlines())
    click_and_type(local, "reader", 34, "image OK")

    # Copying from seat0 must preserve Bob's distinct image.
    click_and_type(bob, "left", 23, "image OK")
    click_and_type(bob, "left", 20, "t")
    tap(bob, 25)  # PRIMARY must leave CLIPBOARD intact.
    axial.wait_until(lambda: "p" in (axial.runtime / "left").read_text().splitlines())
    native = windows()["native"]
    bob.command("view 1280 0")
    click(bob, native["rect"][0][0] - bob.info().origin[0] + 142, 250)
    axial.wait_until(lambda: bob.info().focus == native["id"])
    clients["left"].stdin.close()
    axial.wait_until(lambda: "primary ready" in (axial.runtime / "native").read_text())
    click_and_type(bob, "native", 25, "選択")
    click_and_type(bob, "native", 20, "日本語")
    click_and_type(local, "left", 50, "m")

    pixel = 4 * (92 * 1280 + 222)
    axial.wait_until(lambda: local.capture().pixels[pixel:pixel + 4] == bytes((0, 255, 0, 255)))
    click(local, 222, 92)
    axial.wait_until(lambda: "menu 12 12" in (axial.runtime / "left").read_text())
    assert local.info().focus == left

    tap(local, 35)  # h
    axial.wait_until(lambda: "left" not in windows())
    clients["left"].send_signal(signal.SIGUSR1)
    assert axial.wait_until(lambda: windows().get("left"))["id"] == left
    click_and_type(bob, "right", 48, "b")

    # Only terminate the server that belongs to this disposable session.
    pid = axial.process.pid
    children = Path(f"/proc/{pid}/task/{pid}/children").read_text().split()
    servers = [int(child) for child in children
               if Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")[:2]
               == [b"Xwayland", display.encode()]]
    assert len(servers) == 1, servers
    os.kill(servers[0], signal.SIGKILL)
    axial.wait_until(lambda: set(windows()) == {"native", "reader"})
    click_and_type(local, "native", 46, "c")
