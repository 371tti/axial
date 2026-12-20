def test(axial):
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
