def test(axial):
    for mode in ("invalid-export", "unconfigured"):
        client = axial.launch(axial.bin_dir / "examples/wayland_check", mode)
        assert client.wait(timeout=5) == 0, mode
    # A protocol error must disconnect only the offending client.
    assert not axial.seat("observer").windows()["windows"]
