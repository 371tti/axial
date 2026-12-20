from subprocess import PIPE


def test(axial):
    seat = axial.seat("observer")
    client = axial.launch(axial.bin_dir / "examples/wayland_check", "damage",
                          stdin=PIPE, stdout=PIPE, text=True)
    assert client.stdout.readline().strip() == "mapped"
    win = axial.wait_until(lambda: seat.windows()["windows"])[0]
    axial.seat("mover").wmc(f"place #{win['id']} -128 -64")
    seat.command("view -192 -128")
    seat.command("move 16 16")
    image = seat.capture()
    expected = bytearray(image.pixels)
    # With a 64 px margin, each opposite corner must change in exactly one pixel.
    corners = [(64, 64), (319, 191)]
    for x, y in corners:
        offset = (y * image.width + x) * 4
        assert image.pixels[offset:offset + 4] == bytes((0, 0, 255, 255))
    for step in range(6):
        print("next", file=client.stdin, flush=True)
        assert client.stdout.readline().strip() == "updated"
        x, y = corners[step % 2]
        offset = (y * image.width + x) * 4
        expected[offset:offset + 4] = bytes((0, 255, 0, 255) if step // 2 % 2 == 0 else (0, 0, 255, 255))
        actual = seat.capture().pixels
        if actual != expected:
            differences = [i for i in range(0, len(actual), 4) if actual[i:i+4] != expected[i:i+4]]
            raise AssertionError((step, len(differences), differences[:5], offset, actual[offset:offset+4]))
    print("done", file=client.stdin, flush=True)
    assert client.wait(timeout=3) == 0
