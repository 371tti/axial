import os
import socket
from subprocess import PIPE


def test(axial):
    seat = axial.seat("alice")
    seat.command("move 70 43")
    # Only the scoped connection advertises the image-copy globals.
    with socket.socket(socket.AF_UNIX) as views:
        views.connect(str(axial.runtime / "axial-views.sock"))
        views.sendall(b"open alice\n")
        marker, fds, _, _ = socket.recv_fds(views, 1, 1)
        assert marker == b"F", marker
        fd, = fds
        with socket.socket(fileno=fd), views.makefile("rb") as metadata:
            assert metadata.readline().endswith(b" alice\n")
            client = axial.launch(axial.bin_dir / "examples/wayland_check", "cursor",
                                  pass_fds=(fd,), env=dict(os.environ, WAYLAND_SOCKET=str(fd)),
                                  stdin=PIPE, stdout=PIPE, text=True)

    def expect(position):
        actual = client.stdout.readline().strip()
        assert actual == position, (position, actual)

    expect("70 43")
    seat.command("move 241 175")
    print("next", file=client.stdin, flush=True)
    expect("241 175")
    # Let an unnecessary image update surface before cancelling the frame.
    seat.capture()
    print("next", file=client.stdin, flush=True)
    expect("switch")

    # Keep observing alice while the pointer moves in a second viewport
    # with the same camera. No more input or capture requests drive the animation.
    seat.command("create remote")
    seat.command("attach remote")
    print("next", file=client.stdin, flush=True)
    expect("320 192")
    seat.command("move 483 301")
    for line in client.stdout:
        if line.strip() == "483 301":
            break
    else:
        raise AssertionError("missing final projected cursor position")
    seat.command("detach")
    assert client.wait(timeout=5) == 0
