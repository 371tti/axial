"""Drive the compositor with evdev events. Only the setup seat uses direct placement."""

from functools import partial
from http.server import HTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from subprocess import run
from threading import Thread
from time import sleep

from video import record

SUPER, CTRL, ALT, SHIFT = 125, 29, 56, 42
LEFT, RIGHT, UP, DOWN = 105, 106, 103, 108
TAB, ENTER, ESC = 15, 28, 1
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
        for n, x, y, w, h in [(3, -16, 16, 14, 8), (4, -16, 0, 14, 8), (7, 2, 16, 16, 8),
                              (5, 18, 0, 8, 4), (6, 18, 4, 8, 4)]:
            desk.wmc(f"resize #{n} {w} {h}")
            desk.wmc(f"place #{n} {x * 120} {y * 135}")
        (a.runtime / "dim.css").write_text("svg { opacity: 0.26; }")
        wallpaper = a.runtime / "background.png"
        run(["rsvg-convert", "-w", "1920", "-h", "1080", "-b", "#090e1c",
             "-s", a.runtime / "dim.css", "-o", wallpaper, projects / "dawn.svg"], check=True)
        a.launch("swaybg", "-i", wallpaper, "-m", "fill")
    else:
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

    def glide(self, start, duration, dx, dy, bend_x=0, bend_y=0):
        # Mouse deltas in screen pixels, following a curve between grid cells.
        def move(x, y):
            scale = self.seat.info().zoom
            self.seat.command(f"motion {x * 120 * scale} {-y * 135 * scale}")

        steps = round(duration * 60)
        x = y = 0
        for i in range(1, steps + 1):
            f = i / steps
            u = f * f * (3 - 2 * f)
            bend = 4 * u * (1 - u)
            nx, ny = u * dx + bend * bend_x, u * dy + bend * bend_y
            self.at(start + f * duration, move, nx - x, ny - y)
            x, y = nx, ny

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
                if part.startswith("("):
                    self.at(t + .12, self.tap, SHIFT, 10)
                    part = part[1:]
            word = "info " + part if command == "info" else part
            for n, char in enumerate(word):
                self.at(t + i * .21 + n * .115, self.tap, KEY[char])
            self.at(t + (.65 if command == "info" else .45) + len(word) * .1, self.tap, TAB)
            self.label(t - .08, start + confirm - .23 if i + 1 == len(parts) else t + 1.42,
                       "Complete", (parts[i].removesuffix(part) + "  " if i else "") + word + "    Tab")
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


def hero(seat, desk):
    t = Take(seat)

    def check(window, x, y, *tiles):
        state = seat.info()
        assert state.focus == window and state.origin == (120 * x, 135 * y), state
        if not tiles:
            return
        rects = {w["id"]: w["rect"] for w in desk.windows()["windows"]}
        for n, col, row in tiles:
            assert rects[n][0] == [120 * col, 135 * row], (n, rects)

    # Find the other work areas, then bring the picture back to the editor.
    t.hold(.42, 17.61)
    t.label(.20, 1.58, "Zoom out", "Super + Wheel ↓")
    for i in range(5):
        t.at(.73 + i * .135, seat.command, "scroll 0 1")
    t.label(1.6, 4.29, "Pan", "Super + Mouse")
    t.glide(1.65, 1.23, -10, 10, 5, 5)
    t.glide(2.97, 1.23, 10, -10, -5, -5)
    t.label(4.31, 5.03, "Zoom in", "Super + Wheel ↑")
    for i in range(3):
        t.at(4.41 + i * .13, seat.command, "scroll 0 -1")
    t.at(4.88, check, 1, 0, 0)
    t.label(5.05, 6.31, "Carry", "Super + Ctrl + Mouse")
    t.at(5.06, t.press, CTRL)
    t.glide(5.21, .69, 3, 0)
    t.at(6.15, t.press, CTRL, False)
    t.at(6.18, check, 1, 3, 0, (1, 3, 0))

    # One continuous shortcut. Each destination depends on the previous geometry.
    for i, (title, arrow, key, x, y, view_x, view_y, moved) in enumerate([
        ("Clear overlap", "←", LEFT, 0, 0, 0, 0, []),
        ("Swap", "→", RIGHT, 8, 0, 0, 0, [(2, 0, 0)]),
        ("Close gap", "→", RIGHT, 10, 0, 2, 0, []),
        ("Swap with two", "→", RIGHT, 18, 0, 10, 0, [(5, 10, 0), (6, 10, 4)]),
        ("Align edges", "↑", UP, 18, 4, 10, 4, []),
        ("Meet at corner", "↑", UP, 18, 8, 10, 8, []),
        ("Align above", "←", LEFT, 10, 8, 10, 8, []),
        ("Swap vertically", "↓", DOWN, 10, 4, 10, 4, [(6, 10, 12)]),
    ]):
        when = 6.70 + 1.14 * i
        t.label(when - .35, when + .78, title, "Super + Ctrl + Shift + " + arrow)
        t.at(when, t.tap, CTRL, SHIFT, key)
        t.at(when + .66, check, 1, view_x, view_y, (1, x, y), *moved)

    # Move the focus through all four directions without moving the windows.
    t.hold(18.93, 23.35)
    for when, arrow, key, window, x, y in [
        (15.95, "↑", UP, 6, 10, 8), (17.05, "↑", UP, 7, 2, 16),
        (19.57, "←", LEFT, 3, -16, 16), (20.82, "↓", DOWN, 4, -16, 0),
        (22.07, "→", RIGHT, 2, -8, 0),
    ]:
        t.label(when - .39, when + .65, "Focus", "Super + Ctrl + Alt + " + arrow)
        t.at(when, t.tap, CTRL, ALT, key)
        t.at(when + .62, check, window, x, y)

    t.label(22.82, 23.97, "Origin", "Super + 0")
    t.at(23.03, t.tap, KEY["0"])
    t.at(24, check, 2, 0, 0)
    # The palette supplies the closing parenthesis.
    t.palette(24.38, "call", "dawn |(mon /conf", 6.25)
    t.at(31.42, check, 2, 0, 0, (1, 0, 0), (2, 8, 4), (5, 8, 0))

    # Change the stack, fly to the empty area beside the project logo, then replay.
    t.hold(31.73, 37.48)
    t.label(31.56, 32.96, "Swap", "Super + Ctrl + Shift + ↓")
    t.at(32.15, t.tap, CTRL, SHIFT, DOWN)
    t.at(32.87, check, 2, 0, 0, (2, 8, 0), (5, 8, 4))
    t.label(33, 34.28, "Zoom out", "Super + Wheel ↓")
    for i in range(6):
        t.at(33.19 + i * .125, seat.command, "scroll 0 1")
    t.label(34.31, 37.56, "Pan to open space", "Super + Mouse")
    t.glide(34.44, 2.58, 18, 16, -9, 6)
    t.at(38, check, 2, 18, 16)
    t.palette(38.27, "history", "")
    t.label(41, 42.26, "Restore layout", "Enter")
    t.at(41.36, t.tap, ENTER)
    t.at(42.26, check, 2, 18, 16, (1, 18, 16), (2, 26, 20), (5, 26, 16))
    record(seat, "axial-demo", 43, t.labels, t.events, badge_height=104)


def film(a, seat, desk, launch, terminal, editor, scene):
    desktop(a, desk, launch, terminal, editor, scene == "demo")
    if scene == "demo":
        focus(seat)
        hero(seat, desk)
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
