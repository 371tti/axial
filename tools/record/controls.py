"""Drive the compositor with evdev events. Only the setup seat uses direct placement."""

from functools import partial
from http.server import HTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from subprocess import run
from threading import Thread
from time import sleep

from video import record

SUPER, CTRL, ALT, SHIFT = 125, 29, 56, 42
RIGHT, UP, TAB, ENTER, ESC = 106, 103, 15, 28, 1
KEY = {c: n for first, row in [(16, "qwertyuiop"), (30, "asdfghjkl"), (44, "zxcvbnm")]
       for n, c in enumerate(row, first)}
KEY.update({" ": 57, "/": 53, "0": 11})


def desktop(a, desk, launch, terminal, editor, demo):
    projects = Path.home() / "Projects"
    server = a.resources.enter_context(HTTPServer(
        ("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=projects)))
    Thread(target=server.serve_forever, daemon=True).start()
    a.resources.callback(server.shutdown)
    base = f"http://localhost:{server.server_port}/"
    browser = ["chromium", "--user-data-dir=" + str(Path.home() / ".browser"),
               "--ozone-platform=wayland", "--no-first-run", "--no-default-browser-check",
               "--disable-sync", "--disable-background-networking", "--disable-features=Translate",
               "--password-store=basic", "--disable-gpu", "--force-dark-mode"]
    launch(*browser, base + "dawn.svg")
    launch(*terminal, "-T", "config.yaml", "-e", *editor, "config.yaml", cwd=projects)
    for name in ["Design", "Documents", "Downloads", "Pictures", "Music", "Videos", "Sources"]:
        (Path.home() / name).mkdir()
    launch("nautilus", "--new-window", str(Path.home()))
    if demo:
        launch("axial-ui", "settings", "--config", a.config)
        (projects / "btop.conf").write_text(
            'shown_boxes = "cpu mem"\nshow_disks = false\nclock_format = ""\ntheme_background = false\n')
        launch(*terminal, "--class", "Monitor", "-T", "btop", "-o", "font.size=12",
               "-e", "btop", "-c", "btop.conf", cwd=projects)
        launch(*terminal, "--class", "Source", "-T", "Vim", "-o", "font.size=13",
               "-e", *editor, "axial_socket.py", cwd=projects)
        launch(*browser, "--new-window", base + "social-preview.png")
        for n, x, width in [(5, -24, 12), (6, -12, 12), (4, 24, 10), (7, 34, 16)]:
            desk.wmc(f"resize #{n} {width} 8")
            desk.wmc(f"place #{n} {x * 120} 0")
        (a.runtime / "dim.css").write_text("svg { opacity: 0.26; }")
        wallpaper = a.runtime / "background.png"
        run(["rsvg-convert", "-w", "1920", "-h", "1080", "-b", "#090e1c",
             "-s", a.runtime / "dim.css", "-o", wallpaper, projects / "dawn.svg"], check=True)
        a.launch("swaybg", "-i", wallpaper, "-m", "fill")
    desk.wmc("place #3 1920 0")
    desk.wmc("call #1 | #2")
    desk.command("view -9600 0")
    print(desk.windows())


class Take:
    def __init__(self, seat):
        self.seat = seat
        self.events = []
        self.labels = []

    def press(self, code, down=True):
        self.seat.command(f"key {code} {'down' if down else 'up'}")

    def tap(self, *codes):
        for code in codes:
            self.press(code)
        for code in reversed(codes):
            self.press(code, False)

    def at(self, t, action, *args):
        self.events.append((t, action, *args))

    def label(self, start, end, title, text):
        self.labels.append((start, end, 1876, title, text))

    def hold(self, start, end, *modifiers):
        for code in (SUPER, *modifiers):
            self.at(start, self.press, code)
        for code in (*reversed(modifiers), SUPER):
            self.at(end, self.press, code, False)

    def shoot(self, name, duration):
        record(self.seat, name, duration, self.labels, self.events)

    def palette(self, start, command, text, confirm=3):
        shortcut = {"move": "m", "call": "c", "info": "/", "history": "/"}[command]
        self.at(start, self.tap, SUPER, KEY[shortcut])
        self.label(start - .18, start + .72, command.capitalize(), "Super + " + shortcut.upper())
        if command == "history":
            self.at(start + 1.1, self.tap, UP)
            self.label(start + .74, start + 2.7, "Previous", "↑")
            return
        parts = text.split()
        for i, part in enumerate(parts):
            t = start + .82 + i * 1.52
            if i:
                self.at(t, self.tap, *([SHIFT, 43] if part[0] == "|" else [53]))
                part = part[1:]
            word = "info " + part if command == "info" else part
            for n, char in enumerate(word):
                self.at(t + i * .21 + n * .115, self.tap, KEY[char])
            self.at(t + (.65 if command == "info" else .45) + len(word) * .1, self.tap, TAB)
            self.label(t - .08, start + confirm - .23 if i + 1 == len(parts) else t + 1.42,
                       "Complete", (parts[i][0] + "  " if i else "") + word + "    Tab")
        self.at(start + confirm, self.tap, ENTER)
        self.label(start + confirm - .20, start + confirm + .7, "Run", "Enter")


def focus(seat, x=402):
    sleep(.52)
    seat.command(f"move {x} 756")
    seat.command("button 272 down")
    seat.command("button 272 up")
    sleep(.46)
    assert seat.info().focus == 1, seat.info()


def check_view(seat, x, window):
    current = seat.info()
    assert current.origin == (x, 0) and current.focus == window, current


def hero(seat):
    t = Take(seat)
    t.hold(.54, 6.65)
    t.at(1.05, t.tap, CTRL, SHIFT, RIGHT)
    t.label(.27, 2.09, "Swap", "Super + Ctrl + Shift + →")
    for i in range(8):
        t.at(2.29 + i * .13, seat.command, "scroll 0 1")
    t.label(2.12, 3.65, "Zoom out", "Super + Wheel ↓")
    t.label(3.69, 6.82, "Focus", "Super + Ctrl + Alt + →  × 3")
    for when, x, window in [(4.04, 960, 3), (4.85, 2160, 4), (5.66, 4080, 7)]:
        t.at(when, t.tap, CTRL, ALT, RIGHT)
        t.at(when + .58, check_view, seat, x, window)
    t.at(7.25, check_view, seat, 4080, 7)
    t.palette(7.80, "move", "conf", 2.50)
    t.at(11.1, check_view, seat, 0, 2)
    t.palette(11.79, "call", "dawn |conf", 4.32)
    t.shoot("axial-demo", 18)


def film(a, seat, desk, launch, terminal, editor, scene):
    desktop(a, desk, launch, terminal, editor, scene == "demo")
    if scene == "demo":
        focus(seat)
        hero(seat)
        check_view(seat, 0, 2)
        final = {w["id"]: w["rect"] for w in desk.windows()["windows"]}
        assert final[1] == [[0, 0], [960, 1080]] and final[2] == [[960, 0], [960, 1080]], final
        return
    guides(seat, desk, scene)


def guides(seat, desk, scene):
    def reset(layout="#1 | #2"):
        Take(seat).tap(SUPER, KEY["0"])
        desk.command("view 0 0")
        desk.wmc("place #3 1920 0")
        desk.wmc("call " + layout)
        desk.command("view -9600 0")
        focus(seat, 1240 if layout.startswith("#2") else 402)

    def report():
        print([(w["id"], w["rect"], w["minimized"]) for w in desk.windows()["windows"]])

    def keyboard(name, title, *modifiers):
        reset()
        t = Take(seat)
        t.hold(.62, 2.92, *modifiers)
        t.at(1.47, t.tap, RIGHT)
        names = {CTRL: "Ctrl", SHIFT: "Shift", ALT: "Alt"}
        chord = ["Super", *(names[n] for n in modifiers), "→"]
        t.label(.34, 3.32, title, " + ".join(chord))
        t.shoot(name, 4)
        report()

    if scene in ("keys", "all"):
        keyboard("swap", "Swap", CTRL, SHIFT)
        keyboard("pan", "Pan")
        keyboard("carry", "Carry", CTRL)
        keyboard("resize", "Resize", ALT)

        reset()
        t = Take(seat)
        t.hold(.55, 3.14, CTRL, ALT)
        t.label(.28, 3.51, "Focus", "Super + Ctrl + Alt + →  × 2")
        t.at(1.12, t.tap, RIGHT)
        t.at(1.82, check_view, seat, 0, 2)
        t.at(2.17, t.tap, RIGHT)
        t.shoot("focus", 4)
        check_view(seat, 960, 3)

        keyboard("edge", "Pan to edge", SHIFT)
        keyboard("resize-edge", "Resize to edge", ALT, SHIFT)

    if scene in ("visible", "all"):
        # Before the click, the nearer terminal is in front. The browser covers it completely.
        desk.command("view 0 0")
        desk.wmc("call #1 | #2")
        desk.wmc("resize #2 6 8")
        desk.wmc("place #2 240 0")
        desk.wmc("place #3 1200 0")
        desk.command("view -9600 0")
        seat.command("move 138 752")
        sleep(.7)
        t = Take(seat)
        t.label(.16, 1.5, "Focus", "Click")
        t.at(.79, seat.command, "button 272 down")
        t.at(.90, seat.command, "button 272 up")
        t.at(1.53, check_view, seat, 0, 1)
        t.hold(1.89, 4.04, CTRL, ALT, SHIFT)
        t.at(2.77, t.tap, RIGHT)
        t.label(1.63, 4.32, "Focus visible", "Super + Ctrl + Alt + Shift + →")
        t.shoot("focus-visible", 5)
        check_view(seat, 240, 3)

    if scene in ("mouse", "all"):
        for name, title, mods, chord in [
            ("pan", "Pan", (), ""), ("carry", "Carry", (CTRL,), "Ctrl + "),
            ("resize", "Resize", (ALT,), "Alt + "),
            ("both", "Move and resize", (CTRL, ALT), "Ctrl + Alt + "),
        ]:
            reset()
            t = Take(seat)
            t.hold(.55, 3, *mods)
            t.label(.3, 3.26, title, f"Super + {chord}Mouse")
            for i in range(60):
                f = (i + .5) / 60
                dx = 6 * f * (1 - f) * 6
                t.at(1.16 + i / 50, seat.command, f"motion {dx} 0")
            t.shoot("mouse-" + name, 4)
            report()

    if scene in ("state", "all"):
        reset()
        t = Take(seat)
        t.hold(.57, 3)
        for i in range(5):
            t.at(1.17 + i * .22, seat.command, "scroll 0 1")
        t.label(.32, 3.28, "Zoom out", "Super + Wheel ↓")
        t.shoot("zoom", 4)

        def simple(name, title, key, legend, seconds):
            t = Take(seat)
            t.at(1.12, t.tap, SUPER, key)
            t.label(.38, 2.54, title, "Super + " + legend)
            t.shoot(name, seconds)
            report()

        Take(seat).tap(SUPER, SHIFT, RIGHT)
        sleep(.75)
        print("before origin", seat.info())
        simple("origin", "Origin", KEY["0"], "0", 3)
        reset()
        simple("minimize", "Minimize", KEY["h"], "H", 3)
        simple("restore", "Restore", TAB, "Tab", 3)
        simple("fill", "Fill", KEY["f"], "F", 4)

    if scene in ("wmc", "all"):
        for name in ("move", "call"):
            reset()
            desk.wmc("place #2 2400 0")
            desk.wmc("place #3 960 0")
            sleep(.56)
            t = Take(seat)
            t.palette(.71, name, "ala", 3.3)
            t.shoot(name, 6)
            report()

        for name, operator, layout in [("split", "|", "#2 | #1"), ("vertical", "/", "#1 | #2")]:
            reset(layout)
            t = Take(seat)
            t.palette(.59, "call", f"chr {operator}ala", 4.95)
            t.shoot(name, 7)
            report()

        reset()
        t = Take(seat)
        t.palette(.61, "history", "")
        t.shoot("history", 4)
        t.tap(ESC)
        t.tap(ESC)
        sleep(.7)
        t = Take(seat)
        t.palette(.61, "info", "chr", 3.37)
        t.shoot("info", 6)
        t.tap(ESC)
        t.tap(ESC)
        sleep(.7)

    if scene in ("state", "all"):
        reset()
        simple("close", "Close", KEY["q"], "Q", 3)
