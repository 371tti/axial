def test(axial):
    seat = axial.seat("seat0")

    def mod_zoom():
        seat.command("key 125 down")
        try:
            return seat.info().zoom
        finally:
            seat.command("key 125 up")

    assert mod_zoom() == 0.9
    replacement = axial.config.with_suffix(".new")
    replacement.write_text("ime: inherit\nanimation: {mod_zoom: 0.75}\n")
    replacement.replace(axial.config)
    axial.wait_until(lambda: mod_zoom() == 0.75)
    assert seat.info().zoom == 1
