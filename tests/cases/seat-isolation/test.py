def test(axial):
    # Local seat names are never agent sockets.
    for name in ("Desk", "Guest"):
        assert not (axial.runtime / f"axial-{name}.sock").exists()
    alice, bob = axial.seat("alice"), axial.seat("bob")
    before = bob.info()
    alice.command("pan -80 48")
    alice.command("move 42 64")
    assert alice.info().origin == (-80, 48), alice.info()
    assert bob.info() == before

    bob.command("attach alice")
    bob.command("move 200 100")
    bob.command("zoom 0.5")
    assert alice.info().zoom == 0.5
    assert alice.info().pointer == (42, 64)
    assert bob.info().pointer == (200, 100)
    assert alice.capture().pixels == bob.capture().pixels

    # Both Seats must recover focus when their shared window disappears.
    check = axial.bin_dir / "examples/wayland_check"
    axial.launch(check, "text")
    first = axial.wait_until(lambda: alice.windows()["windows"])[0]["id"]
    front = axial.launch(check, "text")
    axial.wait_until(lambda: len(alice.windows()["windows"]) == 2)
    second = next(w["id"] for w in alice.windows()["windows"] if w["id"] != first)
    for seat in (alice, bob):
        seat.wmc(f"move #{second}")
        assert seat.info().focus == second
    front.terminate()
    axial.wait_until(lambda: alice.info().focus == bob.info().focus == first)

    # Borrow the spare seat, return it, then reload while an agent owns it.
    initial = axial.config.read_text()
    extra = initial.replace("grid:", "  - name: Studio\ngrid:")

    def reload(text, expected):
        offset = len(axial.log.read_text())
        replacement = axial.config.with_suffix(".new")
        replacement.write_text(text)
        replacement.replace(axial.config)
        axial.wait_until(lambda: expected in axial.log.read_text()[offset:])
        assert alice.info().focus == bob.info().focus == first

    reload(extra, "Applied: physical_seats")
    reload(initial, "Applied: physical_seats")
    pool = axial.seat("pool")
    assert pool.command("claim remote") == "reserved-1"
    pool.command("attach alice")
    before = pool.info()
    reload(extra, "Restart required: physical_seats")
    assert pool.info() == before
