"""Record the coordinates and keys that reach a real GTK client."""

import os
from pathlib import Path
import sys

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, Gtk

name = sys.argv[1]
runtime = Path(os.environ["XDG_RUNTIME_DIR"])
events = open(runtime / name, "w", buffering=1)


def record(value):
    print(value, file=events)
    return True


def key(window, event):
    key = Gdk.keyval_name(event.keyval)
    if key == "f":
        window.fullscreen()
    if key == "r":
        window.unfullscreen()
    return record(key)


def allocated(_, size):
    (runtime / (name + ".size")).write_text(f"{size.width}x{size.height}")


window = Gtk.Window(title=name)
window.set_decorated(False)
window.set_default_size(320, 240)
window.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
window.connect("destroy", Gtk.main_quit)
window.connect("button-press-event", lambda _, e: record(f"click {round(e.x)} {round(e.y)}"))
window.connect("key-press-event", key)
window.connect("size-allocate", allocated)
window.show_all()
Gtk.main()
