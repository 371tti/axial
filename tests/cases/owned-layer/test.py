def key(seat, code):
    for state in ("down", "up"):
        seat.command(f"key {code} {state}")


def test(axial):
    owner, other = axial.seat("alice"), axial.seat("bob")
    other.command("attach alice")
    empty = owner.capture().pixels
    owner.command("key 125 down")
    key(owner, 53)  # Super + Slash opens WMC.
    owner.command("key 125 up")
    axial.wait_until(lambda: owner.capture().pixels != empty)

    # A second Seat looking at the same panel cannot cancel it.
    key(other, 1)
    opened = owner.capture().pixels
    key(owner, 30)
    axial.wait_until(lambda: owner.capture().pixels not in (empty, opened))
    key(owner, 1)
    axial.wait_until(lambda: owner.capture().pixels == empty)
