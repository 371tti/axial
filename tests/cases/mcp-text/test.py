import json
from subprocess import PIPE

from mcp_client import Mcp


def test(axial):
    observer = axial.seat("observer")
    mcp = Mcp(axial, "--create", "256x128", "--input")
    mcp.call("start", viewport="work", seat="writer")
    client = axial.launch(axial.bin_dir / "examples/wayland_check", "text", stdout=PIPE, text=True)
    window = axial.wait_until(lambda: observer.windows()["windows"])[0]
    assert mcp.call("windows")["windows"] == [window]
    assert "pid" not in window and "process" not in window
    state = mcp.call("observe")
    result = mcp.call("wmc", observation_id=state["observation_id"], command=f"move #{window['id']}")
    assert result["destination"] == observer.windows()["view"]
    for line in client.stdout:
        print(line.strip())
        if line.strip() == "enabled reserved-1":
            break
    before = observer.info()
    sample = "日本語 abc123 🙂\n次の行"
    state = mcp.call("observe")
    mcp.call("act", observation_id=state["observation_id"], actions=[dict(op="text", text=sample)])
    assert json.loads(client.stdout.readline()) == ["reserved-1", sample]
    assert observer.info() == before
    mcp.close()
