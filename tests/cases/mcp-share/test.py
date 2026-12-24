from mcp_client import Mcp


def test(axial):
    alice = axial.seat("alice")
    assert not (axial.runtime / "axial-pool.sock").exists()
    shared = Mcp(axial, "--share-current")
    assert {t["name"] for t in shared.rpc("tools/list")["tools"]} == {"observe", "wait", "finish"}
    image = shared.call("observe")
    assert image["seat"] is None and image["viewport"] == "Axial-1", image["viewport"]
    idle = shared.call("wait", observation_id=image["observation_id"], timeout_ms=100)
    assert not idle["changed"] and idle["png"] == image["png"]
    alice.command("attach Axial-1")
    axial.launch(axial.bin_dir / "examples/wayland_check", "text")
    axial.wait_until(lambda: alice.windows()["windows"])
    visible = shared.call("wait", observation_id=idle["observation_id"])
    assert visible["changed"]
    alice.command("view 1280 0")
    away = shared.call("wait", observation_id=visible["observation_id"])
    assert away["changed"] and away["png"] == image["png"]
    alice.command("view 0 0")
    restored = shared.call("wait", observation_id=away["observation_id"])
    assert restored["changed"] and restored["png"] == visible["png"]
    alice.command("key 125 down")
    changed = shared.call("wait", observation_id=restored["observation_id"])
    assert changed["changed"] and changed["png"] != restored["png"]
    alice.command("key 125 up")
    shared.call("finish")
    shared.call("observe", reject=True)  # A finished share must not follow the active output.
    shared.close()
