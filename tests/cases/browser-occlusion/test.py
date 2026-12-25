"""Play a real video behind Axial Settings, with and without debug damage."""

from pathlib import Path
import shutil
from statistics import median
import time
from unittest import SkipTest


intervals = {}


def measure(name):
    # Let placement and UI animations settle. Capturing here would force a submit.
    time.sleep(0.9)
    start = time.monotonic_ns()
    time.sleep(1.2)
    intervals[name] = (start, time.monotonic_ns())


def test(axial):
    browsers = ("microsoft-edge-dev", "microsoft-edge-stable", "microsoft-edge",
                "chromium", "google-chrome")
    browser = next((name for name in browsers if shutil.which(name)), None)
    if not browser:
        raise SkipTest("requires Edge, Chromium or Chrome with MP4 playback")

    seat = axial.seat("mover")
    seat.command("attach Axial-1")

    def place(window, x=192):
        seat.wmc(f"place #{window} {x} 112")
        seat.command("view 0 0")

    def window(predicate):
        return axial.wait_until(lambda: next(
            (w["id"] for w in seat.windows()["windows"] if predicate(w)), None), timeout=14)

    page = axial.runtime / "video.html"
    video = Path("docs/assets/axial-controls.mp4").resolve().as_uri()
    page.write_text(f"""<!doctype html><title>Loading</title>
<body style="margin:0;height:100vh;display:grid;place-items:center;background:#222">
<video width="640" autoplay loop muted playsinline src="{video}"></video>
<script>document.querySelector("video").requestVideoFrameCallback(
    () => document.title = "Axial video");</script>""")
    axial.launch(browser, "--ozone-platform=wayland", "--no-first-run",
                 "--no-default-browser-check", "--disable-background-networking",
                 "--disable-sync", f"--user-data-dir={axial.runtime}/profile", page.as_uri())
    back = window(lambda w: "Axial video" in w["title"])
    place(back)
    # The browser toolbar can repaint through rounded corners during startup.
    time.sleep(2)
    measure("visible")

    axial.launch(axial.bin_dir / "axial", "settings", "--config", axial.config)
    front = window(lambda w: w["app"] == "axial-settings")
    place(front)
    rects = {w["id"]: w["rect"] for w in seat.windows()["windows"]}
    assert rects[back] == rects[front], rects
    measure("covered")

    def shortcut(code):
        # Session commands require the real WMC panel.
        for key in ("125 down", f"{code} down", f"{code} up", "125 up"):
            seat.command(f"key {key}")
        axial.wait_until(lambda: seat.info().focus == 0)
        time.sleep(0.25)
        seat.command("key 28 down")
        seat.command("key 28 up")
        axial.wait_until(lambda: seat.info().focus == front)

    shortcut(32)  # Mod+D, debug damage
    measure("covered-debug")
    place(front, 752)
    measure("partial")
    place(front, 1600)
    measure("revealed")
    shortcut(48)  # Mod+B, blur behind the browser
    measure("blur")
    place(front)
    measure("covered-blur")


def check_trace(rows):
    events = [r for r in rows if r["viewport"] == "0"]
    pixels = {}
    draws = {}
    for name, (start, end) in intervals.items():
        sample = [r for r in events if start <= int(r["at_ns"]) < end]
        inspections = sum(r["event"] == "inspect" for r in sample)
        submits = [r for r in sample if r["event"] == "submit"]
        print(name, "inspections", inspections, "submits", len(submits))
        if name.startswith("covered"):
            assert not submits, (name, submits[0])
            assert inspections >= 5, f"video stopped while {name}"
        else:
            assert len(submits) >= 5, f"no continuous playback while {name}"
            pixels[name] = median(int(r["redraw_pixels"]) for r in submits)
            draws[name] = median(int(r["draw_calls"]) for r in submits)
    assert 0 < pixels["partial"] < min(pixels["visible"], pixels["revealed"]), pixels
    # Confirm that both commands actually changed rendering.
    assert draws["visible"] < draws["revealed"] < draws["blur"], draws
