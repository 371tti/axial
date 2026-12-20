from struct import unpack

from mcp_client import Mcp


def test(axial):
    seat = axial.seat("observer")
    for w, h in [(3840, 2160), (2160, 3840), (1921, 1081)]:
        mcp = Mcp(axial, "--create", "1280x720", "--input", "--share-current")
        start = dict(viewport="work", seat="operator")
        mcp.call("start", **start, size=[3841, 2160], reject=True)
        assert mcp.call("start", **start, size=[w, h])["size"] == [w, h]
        shared = mcp.call("observe", source="shared", region=[0, 0, 1, 1])
        mcp.call("viewport", observation_id=shared["observation_id"], zoom=2, reject=True)
        image = mcp.call("observe")
        png = image["png"]
        assert png[:8] == b"\x89PNG\r\n\x1a\n" and unpack(">II", png[16:24]) == (w, h)
        for x, y in [(0, 0), (w-1, 0), (w-1, h-1), (0, h-1)]:
            mcp.call("act", observation_id=image["observation_id"],
                     actions=[dict(op="move", x=x, y=y)])
            image = mcp.call("observe", region=[x, y, 1, 1])
            assert image["camera"]["pointer"] == [x, y], image["camera"]
        mcp.close()
        axial.wait_until(lambda: all(v["name"] != "work" for v in seat.viewports()))
