"""Record the coordinates and keys that reach a real GTK client."""

import os
from pathlib import Path
import random
import signal
import sys

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("GdkPixbuf", "2.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GdkPixbuf, GLib, GLibUnix, Gtk

name = sys.argv[1]
wayland = os.environ["GDK_BACKEND"] == "wayland"
runtime = Path(os.environ["XDG_RUNTIME_DIR"])
events = open(runtime / name, "w", buffering=1)


def record(value):
    print(value, file=events)
    return True


def menu(parent, x, y):
    popup = Gtk.Window(type=Gtk.WindowType.POPUP)
    popup.set_transient_for(parent)
    popup.set_default_size(160, 100)
    popup.move(x, y)
    popup.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
    popup.connect("button-press-event", lambda _, e: record(f"menu {round(e.x)} {round(e.y)}"))
    popup.show_all()
    return popup


def key(window, event):
    key = Gdk.keyval_name(event.keyval)
    if key == "f":
        window.fullscreen()
    elif key == "r":
        window.unfullscreen()
    elif key == "m":
        x, y = window.get_position()
        parent = menu(window, x + 80, y + 60)
        child = menu(parent, x + 210, y + 80)
        style = Gtk.CssProvider()
        style.load_from_data(b"window {background: #00ff00;}")
        child.get_style_context().add_provider(style, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    elif key in ("i", "g"):
        # Distinct images in each direction, both large enough for INCR.
        pixels = random.Random(key).randbytes(320 * 240 * 4)
        clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
        if key == ("i" if wayland else "g"):
            clipboard.set_image(GdkPixbuf.Pixbuf.new_from_bytes(
                GLib.Bytes.new(pixels), GdkPixbuf.Colorspace.RGB, True, 8, 320, 240, 320 * 4
            ))
        else:
            def received(_, image, data):
                if image is None:
                    return record("no image")
                return record("image OK" if image.get_pixels() == pixels else "image corrupt")

            clipboard.request_image(received, None)
    elif key in ("t", "p", "d"):
        clipboard = Gtk.Clipboard.get(Gdk.SELECTION_PRIMARY if key == "p" else Gdk.SELECTION_CLIPBOARD)
        if wayland:
            clipboard.request_text(lambda _, text, data: record(text), None)
        else:
            text = {"p": "選択", "t": "日本語", "d": "日本語の続き"}[key]
            clipboard.set_text(text, -1)
    elif key == "h":
        window.hide()
    # Publish ownership, then block GTK before it can reply to TARGETS.
    if not wayland and key in ("p", "d", "g"):
        window.get_display().sync()
        record(key)
        sys.stdin.buffer.read(1)
        return True
    return record(key)


def allocated(_, size):
    (runtime / (name + ".size")).write_text(f"{size.width}x{size.height}")


if name == "native":
    primary = Gtk.Clipboard.get(Gdk.SELECTION_PRIMARY)
    primary.connect("owner-change", lambda cb, _: record("primary ready") if cb.wait_is_text_available() else None)
elif name == "reader":
    cb = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    cb.connect("owner-change", lambda cb, _: record("image ready") if cb.wait_is_image_available() else None)

window = Gtk.Window(title=name)
window.set_decorated(False)
window.set_default_size(320, 240)
if name == "right":
    geometry = Gdk.Geometry()
    geometry.base_width, geometry.base_height = 4, 6
    geometry.width_inc, geometry.height_inc = 11, 21
    window.set_geometry_hints(None, geometry, Gdk.WindowHints.BASE_SIZE | Gdk.WindowHints.RESIZE_INC)
if name == "video":
    geometry = Gdk.Geometry()
    geometry.min_aspect = geometry.max_aspect = 16 / 9
    window.set_geometry_hints(None, geometry, Gdk.WindowHints.ASPECT)
window.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
window.connect("destroy", Gtk.main_quit)
window.connect("button-press-event", lambda _, e: record(f"click {round(e.x)} {round(e.y)}"))
window.connect("key-press-event", key)
window.connect("size-allocate", allocated)
GLibUnix.signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, lambda: window.present() or True)
window.show_all()
Gtk.main()
