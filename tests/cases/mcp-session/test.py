"""Release the only spare seat without closing the host's stdio connection."""
from mcp_client import Mcp


def test(axial):
    observer = axial.seat("observer")
    mcp = Mcp(axial, "--create", "256x128", "--input", "--idle-timeout", "1")

    def released():
        return all(v["name"] != "work" for v in observer.viewports())

    def begin():
        mcp.call("start", viewport="work", seat="operator")
        return mcp.call("observe")["observation_id"]

    first = begin()
    mcp.call("finish", unexpected=True, reject=True)
    assert not released()
    mcp.call("finish")
    axial.wait_until(released)

    second = begin()
    assert second != first
    mcp.call("viewport", observation_id=first, zoom=2, reject=True)
    # Waiting longer than the idle interval is a live tool call.
    last = mcp.call("wait", observation_id=second, timeout_ms=1250)
    assert not last["changed"]
    axial.wait_until(released)
    mcp.call("observe", reject=True)
    assert begin() != last["observation_id"]
    mcp.close()
    axial.wait_until(released)
