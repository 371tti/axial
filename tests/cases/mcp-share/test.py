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
    # The other half changes while this crop stays empty. A timeout hands
    # out a fresh ID, and a later update entering the crop must wake it.
    target = alice.windows()["windows"][0]["id"]
    alice.wmc(f"resize #{target} 192px 192px")
    alice.wmc(f"place #{target} 0 0")
    region = [496, 128, 32, 128]
    crop = shared.call("observe", region=region)
    alice.wmc(f"place #{target} 64 0")
    still = shared.call("wait", observation_id=crop["observation_id"], timeout_ms=100)
    assert not still["changed"] and crop["png"] == still["png"]
    assert still["observation_id"] != crop["observation_id"]
    alice.wmc(f"place #{target} 416 0")
    entered = shared.call("wait", observation_id=still["observation_id"])
    assert entered["changed"] and entered["png"] != crop["png"]
    restored = shared.call("observe")
    alice.command("key 125 down")
    changed = shared.call("wait", observation_id=restored["observation_id"])
    assert changed["changed"] and changed["png"] != restored["png"]
    alice.command("key 125 up")
    shared.call("finish")
    shared.call("observe", reject=True)  # A finished share must not follow the active output.
    shared.close()
