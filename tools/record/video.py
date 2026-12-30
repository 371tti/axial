"""Record the physical output on a monotonic clock. Only the key legend is overlaid."""

from collections import deque
from html import escape
from math import pi
import os
from pathlib import Path
import subprocess
from time import monotonic, sleep

import cairo
import gi

gi.require_version("Pango", "1.0")
gi.require_version("PangoCairo", "1.0")
from gi.repository import Pango, PangoCairo

OUT = Path(os.environ["OUT"])
W, H, FPS = 1920, 1080, 60


def badge(title, keys, color="#91def7", *, height):
    image = cairo.ImageSurface(cairo.FORMAT_ARGB32, W, height)
    ctx = cairo.Context(image)
    scale = height / 80
    ctx.translate(W * (1 - scale), 0)
    ctx.scale(scale, scale)
    text = PangoCairo.create_layout(ctx)
    text.set_font_description(Pango.FontDescription("Adwaita Sans 24"))
    text.set_markup(f'<span weight="bold" foreground="{color}">{escape(title)}</span>   {escape(keys)}', -1)
    width, text_height = text.get_pixel_size()
    ctx.set_source_rgb(.247, .247, .255)
    ctx.arc(W - 40, 40, 40, -pi / 2, pi / 2)
    ctx.arc(W - width - 24, 40, 40, pi / 2, 3 * pi / 2)
    ctx.fill()
    ctx.set_source_rgb(.98, .98, .99)
    ctx.move_to(W - width - 32, (80 - text_height) / 2)
    PangoCairo.show_layout(ctx, text)
    return image


def record(seat, name, duration, labels, events=(), start=None, *, bottom=44, badge_height=80):
    overlays = [(t, end, right, badge(*text, height=badge_height)) for t, end, right, *text in labels]
    pending = deque(sorted(events, key=lambda event: event[0]))
    raw = Path(os.environ["XDG_RUNTIME_DIR"]) / "take.bgra"
    seat.capture()
    start = start or monotonic()
    last = None
    missed = 0
    frame = 0
    with raw.open("wb") as stream:
        while frame < duration * FPS:
            sleep(max(0, start + frame / FPS - monotonic()))
            while pending and pending[0][0] <= monotonic() - start:
                _, action, *args = pending.popleft()
                action(*args)
            shot = seat.capture()
            assert (shot.width, shot.height) == (W, H)
            t = monotonic() - start
            pixels = bytearray(shot.pixels)
            surface = cairo.ImageSurface.create_for_data(pixels, cairo.FORMAT_RGB24, W, H)
            ctx = cairo.Context(surface)
            for begin, end, right, image in overlays:
                if begin <= t < end:
                    ctx.set_source_surface(image, right - W, H - badge_height - bottom)
                    ctx.paint_with_alpha(min(1, (t - begin) / .10, (end - t) / .10))
            surface.flush()
            # A slow capture must never stretch gestures or desynchronise the two seats.
            copies = max(1, min(duration * FPS, round(t * FPS)) - frame)
            for _ in range(copies - 1):
                stream.write(last or pixels)
            stream.write(pixels)
            last = pixels
            frame += copies
            missed += copies - 1
    assert not pending
    print(name, frame, "frames,", missed, "repeated,", seat.info())
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra",
        "-s", f"{W}x{H}", "-r", str(FPS), "-i", raw,
        "-vf", "scale=out_color_matrix=bt709,format=yuv420p", "-colorspace", "bt709",
        "-color_primaries", "bt709", "-color_trc", "bt709", "-an", "-c:v", "libx264",
        "-threads", "10", "-crf", "14", "-preset", "fast", "-g", "60",
        "-movflags", "+faststart", OUT / f"{name}.mp4",
    ], check=True)
    raw.unlink()
