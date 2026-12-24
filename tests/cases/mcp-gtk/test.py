import json
from pathlib import Path
import sys
from unittest import SkipTest

from mcp_client import Mcp


def test(axial):
    try:
        import gi
        gi.require_version("Gtk", "4.0")
    except (ImportError, ValueError) as error:
        raise SkipTest(str(error)) from error

    observer = axial.seat("observer")
    mcp = Mcp(axial, "--create", "1280x720", "--input", "--config", Path(__file__).with_name("config.yaml"))
    mcp.call("start", viewport="work", seat="writer")
    axial.launch(sys.executable, Path(__file__).with_name("widgets.py"))

    def events(tag):
        rows = (axial.runtime / "events").read_text().splitlines()
        return [e[1:] for e in map(json.loads, rows) if e[0] == tag]

    def windows():
        return {w["title"]: w["id"] for w in mcp.call("windows")["windows"]}

    def apply(tool, **args):
        state = mcp.call("observe", region=[0, 0, 1, 1])
        return mcp.call(tool, observation_id=state["observation_id"], **args)

    axial.wait_until(lambda: {"Button", "Other"} <= windows().keys())
    ids = windows()
    button, editor = ids["Button"], ids["Other"]
    apply("wmc", command=f"place #{button} 1600 192")
    apply("wmc", command=f"place #{editor} 160 192")
    apply("viewport", zoom=0.25)

    def gesture(**action):
        apply("wmc", command=f"move #{editor}")
        apply("viewport", origin=[0, 0])
        state = mcp.call("observe", region=[0, 0, 1, 1])
        assert state["camera"]["focused_window"] == editor, state["camera"]
        assert state["camera"]["zoom"] == 0.25, state["camera"]
        mcp.call("act", observation_id=state["observation_id"], actions=[action])

    before = observer.info()
    # Button center in World (1840, 352) projects to (940, 362).
    gesture(op="click", x=940, y=362)
    axial.wait_until(lambda: events("click"))
    state = mcp.call("observe", region=[0, 0, 1, 1])["camera"]
    assert state["focused_window"] == button, state
    assert events("click") == [[]]
    assert observer.info() == before

    gesture(op="drag", path=[[940, 362], [948, 366]])
    axial.wait_until(lambda: len(events("release")) == 2)
    press, release = events("press"), events("release")
    assert press[0] == release[0] == press[1], (press, release)
    delta = [b - a for a, b in zip(press[1], release[1])]
    assert abs(delta[0] - 32) < 0.01 and abs(delta[1] - 16) < 0.01, delta

    # Track actual GTK hover positions, not just the last logical pointer value.
    def hover(start, end, y):
        apply("viewport", origin=[0, 0])
        apply("act", actions=[dict(op="move", x=start, y=y, duration_ms=0)])
        count = len(events("motion"))
        apply("act", actions=[dict(op="move", x=end, y=y)])
        axial.wait_until(lambda: len(events("motion")) > count + 1)
        xs = [x for x, _ in events("motion")[count:]]
        assert any(120 < x < 360 for x in xs), xs
        assert xs == sorted(xs), xs

    # Same path in the widget, first visible only on the zoomed-out camera,
    # then also on the primary output. Do not capture between motion events.
    hover(900, 980, 362)
    apply("viewport", zoom=1)
    apply("wmc", command=f"place #{button} 640 192")
    hover(720, 1040, 368)
    # The left part of the button is inside the 1x view. The camera must
    # wait until release, even when GTK starts receiving drag motion.
    observer.wmc(f"place #{button} 1120 192")
    observer.wmc(f"move #{editor}")
    observer.command("view 0 0")
    observer.command("move 1200 368")
    observer.command("button 272 down")
    held = observer.info()
    assert held.focus == button and held.origin == (0, 0), held
    observer.command("motion 4 0")
    assert observer.info().origin == held.origin
    observer.command("button 272 up")
    assert observer.info().origin == (320, 0), observer.info()
    apply("wmc", command=f"move #{button}")
    assert mcp.call("windows")["view"][0] == [320, 0]
    mcp.close()
