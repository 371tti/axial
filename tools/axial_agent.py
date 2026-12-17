"""Synchronous Computer Use API for one local Axial Seat per connection."""

from contextlib import ExitStack, contextmanager
from dataclasses import dataclass
import os
from pathlib import Path
import re
import socket
import struct
import zlib


class CommandError(RuntimeError):
    """Axial rejected a request. The connection is still usable."""


@dataclass(frozen=True)
class Frame:
    width: int
    height: int
    frame_id: int
    bgra: bytes

    def png(self) -> bytes:
        """Encode the opaque composition as RGB PNG, top row first."""
        def chunk(kind, data):
            return (struct.pack(">I", len(data)) + kind + data
                    + struct.pack(">I", zlib.crc32(data, zlib.crc32(kind))))

        header = struct.pack(">IIBBBBB", self.width, self.height, 8, 2, 0, 0, 0)
        stride = self.width * 4
        row = bytearray(1 + self.width * 3)  # PNG filter 0
        encoder = zlib.compressobj(level=1)
        compressed = bytearray()
        for pos in range(0, len(self.bgra), stride):
            for channel in range(3):
                row[1 + channel::3] = self.bgra[pos + 2 - channel:pos + stride:4]
            compressed.extend(encoder.compress(row))
        compressed.extend(encoder.flush())
        return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                + chunk(b"IDAT", compressed) + chunk(b"IEND", b""))


@dataclass(frozen=True)
class View:
    width: int
    height: int
    pointer: tuple[float, float]
    origin: tuple[int, int]
    scale: float
    focus: int | None


class Seat:
    """Use Seat('alice') for a fixed Seat or Seat.claim('agent') for a spare."""

    def __init__(self, name: str | Path):
        if isinstance(name, Path):
            path = name
            name = path.stem.removeprefix("axial-")
        else:
            if not re.fullmatch(r"[A-Za-z0-9_-]{1,32}", name):
                raise ValueError("Invalid Seat name")
            path = Path(os.environ["XDG_RUNTIME_DIR"]) / f"axial-{name}.sock"
        self.name = name
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
            sock.settimeout(10)
            sock.connect(os.fspath(path))
            self._stream = sock.makefile("rwb")

    @classmethod
    def claim(cls, name: str):
        seat = cls("pool")
        try:
            seat.name = seat.request("claim", name)
            return seat
        except BaseException:
            seat.close()
            raise

    def close(self):
        self._stream.close()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def request(self, *args) -> str | Frame:
        """One request. Pass each argument separately to preserve line framing."""
        words = list(map(str, args))
        if not words or any(s.split() != [s] for s in words):
            raise ValueError("Expected nonempty tokens without whitespace")
        line = (" ".join(words) + "\n").encode()
        if len(line) > 256:
            raise ValueError("Axial request exceeds 256 bytes")
        stream = self._stream
        try:
            stream.write(line)
            stream.flush()
            reply = stream.readline()
            if not reply.endswith(b"\n"):
                raise ConnectionError("Seat unavailable or disconnected")
            status, _, data = reply.decode().rstrip().partition(" ")
            if status == "ERR":
                raise CommandError(data)
            if status == "OK":
                return data
            if status != "BGRA8":
                raise ConnectionError("Unexpected reply from Axial")
            width, height, frame = map(int, data.split())
            size = width * height * 4
            pixels = stream.read(size)
            if len(pixels) != size:
                raise ConnectionError("Incomplete viewport frame")
            return Frame(width, height, frame, pixels)
        except (OSError, ValueError):
            self.close()
            raise

    def viewports(self) -> list[str]:
        return self.request("list").split()

    def attach(self, viewport: str):
        self.request("attach", viewport)

    def detach(self):
        self.request("detach")

    def info(self) -> View:
        w, h, x, y, left, bottom, scale, focus = self.request("info").split()
        return View(int(w), int(h), (float(x), float(y)), (int(left), int(bottom)),
                    float(scale), int(focus) or None)

    def windows(self) -> dict[int, tuple[float, float, float, float]]:
        """Window ID to screen-space (x, y, width, height), including offscreen."""
        result = {}
        for item in self.request("windows").split():
            ident, x, y, w, h = item.split(",")
            result[int(ident)] = (float(x), float(y), float(w), float(h))
        return result

    def capture(self, viewport: str | None = None) -> Frame:
        return self.request("capture") if viewport is None else self.request("capture", viewport)

    def move(self, x, y):
        self.request("move", x, y)

    def motion(self, dx, dy):
        self.request("motion", dx, dy)

    def scroll(self, dx, dy):
        self.request("scroll", dx, dy)

    @contextmanager
    def hold(self, code: int, *, button=False):
        """Hold an evdev key or mouse button for the duration of a gesture."""
        device = "button" if button else "key"
        self.request(device, code, "down")
        try:
            yield
        finally:
            if not self._stream.closed:
                self.request(device, code, "up")

    def click(self, x, y, button=272):
        self.move(x, y)
        with self.hold(button, button=True):
            pass

    def press(self, *codes: int):
        """Press an evdev chord and release it in reverse order."""
        with ExitStack() as held:
            for code in codes:
                held.enter_context(self.hold(code))
