"""Wire format shared by the GTK preview and headless tests."""

from typing import NamedTuple


class Frame(NamedTuple):
    width: int
    height: int
    frame_id: int
    pixels: bytes


def exchange(sock, stream, command):
    if "\n" in command:
        raise ValueError("expected one command")
    sock.sendall(command.encode() + b"\n")
    reply = stream.readline().decode().strip()
    if not reply:
        raise ConnectionError("Viewport socket closed")
    if not reply.startswith("BGRA8 "):
        return reply
    width, height, frame_id = map(int, reply.split()[1:])
    pixels = stream.read(width * height * 4)
    if len(pixels) != width * height * 4:
        raise ConnectionError("Incomplete viewport frame")
    return Frame(width, height, frame_id, pixels)
