def test(axial):
    seat = axial.seat("seat0")

    def mod_zoom():
        seat.command("key 125 down")
        try:
            return seat.info().zoom
        finally:
            seat.command("key 125 up")

    def tap(key):
        seat.command(f"key {key} down")
        seat.command(f"key {key} up")
        return seat.info().zoom

    # Zoom around the same center as the wheel, even with the cursor off center.
    seat.command("move 10 20")
    seat.command("key 125 down")
    before = seat.info()
    enlarged = tap(104)  # PageUp
    assert enlarged > before.zoom
    seat.command("scroll 0 1")
    assert abs(seat.info().zoom - before.zoom) < 1e-9
    assert tap(109) < before.zoom  # PageDown
    assert seat.info().origin == before.origin
    seat.command("key 125 up")
    assert seat.info().zoom == 1
    assert mod_zoom() == 0.9
    seat.command("key 125 down")
    replacement = axial.config.with_suffix(".new")
    replacement.write_text("ime: inherit\ngrid: [10, 10]\nanimation: {mod_zoom: 0.75}\n")
    replacement.replace(axial.config)
    assert seat.info().zoom == 0.9
    seat.command("key 125 up")
    axial.wait_until(lambda: mod_zoom() == 0.75)
    assert seat.info().zoom == 1
    assert "Applied: animation. Restart required: grid" in axial.log.read_text()

    # Compile a visible grid, then invalidate the same source on reload.
    shader = axial.runtime / "grid.slang"
    shader.write_text("float4 decorate(Decoration d)"
                      "{ return float4(d.progress, 0, 0, 1) * d.amount; }")
    replacement.write_text("ime: inherit\nanimation: {duration_ms: 0, mod_zoom: 0.75}\n"
                           "shaders: {grid: grid.slang}\n")
    replacement.replace(axial.config)
    axial.wait_until(lambda: "shaders" in axial.log.read_text())

    def grid():
        seat.command("key 125 down")
        try:
            return seat.capture().pixels
        finally:
            seat.command("key 125 up")

    red = grid()
    assert red.count(bytes((0, 0, 255, 255))) > 100
    shader.write_text("invalid shader")
    axial.config.write_text(axial.config.read_text())
    axial.wait_until(lambda: "Settings reload failed" in axial.log.read_text())
    assert grid() == red
