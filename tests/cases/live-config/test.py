def test(axial):
    seat = axial.seat("seat0")

    def mod_zoom():
        seat.command("key 125 down")
        try:
            return seat.info().zoom
        finally:
            seat.command("key 125 up")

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
    shader.write_text("float4 decorate(float2 p, float2 s, float4 c, float4 v)"
                      "{ return float4(1, 0, 0, 1); }")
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
