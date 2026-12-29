"""Drive the real panel through an independent, non-primary Seat."""
from mcp_client import Mcp


def test(axial):
    observer = axial.seat("observer")
    mcp = Mcp(axial, "--create", "1200x800", "--input")
    mcp.call("start", viewport="work", seat="writer")
    app = axial.launch(axial.bin_dir / "axial", "info", "--config", axial.config)
    win = axial.wait_until(lambda: observer.windows()["windows"])[0]
    target = f"#{win['id']}"
    # The information and settings launchers must reuse the same editor.
    again = axial.launch(axial.bin_dir / "axial", "settings", "--config", axial.config)
    assert again.wait(timeout=5) == 0
    other = axial.launch(axial.bin_dir / "axial", "settings", "--config", axial.runtime / "other.yaml")
    assert other.wait(timeout=5) == 1
    assert [w["id"] for w in observer.windows()["windows"]] == [win["id"]]

    def observe():
        return mcp.call("observe", region=[0, 0, 1, 1])

    def act(*actions):
        mcp.call("act", observation_id=observe()["observation_id"], actions=list(actions))

    def key(*keys):
        return dict(op="key", keys=keys)

    def text(value):
        return dict(op="text", text=value)

    def size():
        return observer.windows()["windows"][0]["rect"][1]

    def open_panel():
        axial.wait_until(lambda: observe()["camera"]["focused_window"] == win["id"])
        act(key("Super", "Slash"))
        axial.wait_until(lambda: observe()["camera"]["focused_window"] is None)

    mcp.call("wmc", observation_id=observe()["observation_id"], command=f"move {target}")
    open_panel()
    act(text("resi"), key("Down"), key("Escape"), key("Down"), key("Enter"),
        text(f"pid:{app.pid}"), key("Up"), key("Tab"), text("50vw 100vh"))
    assert size() == [400, 320], size()
    act(key("Enter"))
    axial.wait_until(lambda: size() == [600, 800])
    # An edit recalled from history has to resolve against the new window state.
    open_panel()
    act(key("Up"), key("Ctrl", "Backspace"), text("50vh"), key("Enter"))
    axial.wait_until(lambda: size() == [600, 400])
    # A blank column occupies its share of the layout.
    open_panel()
    act(text(f"call _ | {target}"), key("Enter"))
    axial.wait_until(lambda: size() == [600, 800])
    pos = observer.windows()["windows"][0]["rect"]
    assert pos == [[600, 0], [600, 800]], pos
    # An invalid second reference must leave the original placement untouched.
    open_panel()
    act(text(f"call {target} | {target}"), key("Enter"))
    assert observe()["camera"]["focused_window"] is None
    assert observer.windows()["windows"][0]["rect"] == pos
    act(key("Escape"))

    # Stats belong to the local panel, even when the calling Seat has input.
    axial.wait_until(lambda: observe()["camera"]["focused_window"] == win["id"])
    rejected = mcp.call("wmc", observation_id=observe()["observation_id"],
                        command="info stats", reject=True)
    assert "local command panel" in rejected["reason"], rejected

    def body():
        # Keep the blinking caret in the command field outside the sample.
        return mcp.call("observe", region=[240, 220, 720, 320])

    def changed(ms):
        result = mcp.call("wait", observation_id=body()["observation_id"], timeout_ms=ms)
        assert result["camera"]["focused_window"] is None
        return result["changed"]

    def check_updates(active):
        # Let the panel finish resizing before checking a full refresh period.
        axial.wait_until(lambda: not changed(300))
        assert changed(1600) == active, "unexpected stats refresh state"

    open_panel()
    act(text("info stats"), key("Enter"))
    check_updates(True)
    before = body()["png"]
    act(key("Enter"))
    axial.wait_until(lambda: body()["png"] != before, timeout=0.8)
    axial.log.with_name("wmc-stats.png").write_bytes(mcp.call("observe")["png"])
    act(key("Escape"))
    check_updates(False)
    act(key("Escape"))

    open_panel()
    act(text("info stats viewport:work"), key("Enter"))
    check_updates(True)
    act(key("Backspace"))
    check_updates(False)
    act(key("Escape"))
    assert observer.windows()["windows"][0]["rect"] == pos

    # Another Seat can hide the editor while the command panel owns focus.
    open_panel()
    observer.wmc(f"minimize {target}")
    axial.wait_until(lambda: observer.windows()["windows"][0]["minimized"])
    act(text("sett"), key("Ctrl", "P"), key("Ctrl", "N"), text("ings"), key("Enter"))
    axial.wait_until(lambda: observe()["camera"]["focused_window"] == win["id"])
    mcp.close()
